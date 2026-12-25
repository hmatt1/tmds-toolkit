//! What is known about every command, and the macros that make it, the structs and the lookup by name out of one description of each.

use serde_json::{Value as Json, json};

use crate::shape::{Needs, Visit};

/// The kinds of session.md §3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandKind {
    /// Changes the document, and can be undone.
    Edit,
    /// Takes effect at once and is not undone.
    View,
    /// Starts long work, and answers with its job.
    Job,
    /// For whoever is at the wheel. Not undone; what is kept of a drive is an edit of its own.
    Drive,
    /// Makes a run, keeps it or ends it: a step like an edit, that needs more than the document.
    Run,
    /// Undo itself.
    Undo,
    /// Changes nothing.
    Query,
}

#[derive(Clone, Copy, Debug)]
pub struct FieldSpec {
    pub name: &'static str,
    pub doc: &'static str,
    pub optional: bool,
    pub schema: fn() -> Json,
    pub visit: fn(&mut Json, &mut Visit),
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub name: &'static str,
    pub kind: CommandKind,
    pub doc: &'static str,
    pub fields: &'static [FieldSpec],
    /// Whoever holds the session does it: it needs files, or other callers.
    pub of_the_host: bool,
}

impl Spec {
    /// Looks through the parameters of a call as they were written.
    pub fn visit(&self, params: &mut Json, seen: &mut Visit) {
        for f in self.fields {
            if let Some(v) = params.get_mut(f.name) {
                (f.visit)(v, seen);
            }
        }
    }

    /// What a call with these parameters does outside of the session.
    pub fn needs(&self, params: &mut Json) -> Needs {
        let mut seen = Visit::default();
        self.visit(params, &mut seen);
        seen.needs
    }

    /// The parameters, as JSON Schema.
    pub fn schema(&self) -> Json {
        let property = |f: &FieldSpec| {
            let mut s = (f.schema)();
            crate::shape::limit(&mut s, self.name, f.name);
            // What the type says of itself is about its parts; this is about the field.
            let doc = f.doc.split_whitespace().collect::<Vec<_>>().join(" ");
            let more = s.get("description").and_then(Json::as_str);
            s["description"] = match more {
                Some(more) => format!("{doc} {more}").into(),
                None => doc.into(),
            };
            (f.name.to_owned(), s)
        };
        let all: serde_json::Map<String, Json> = self.fields.iter().map(property).collect();
        let needed = self.fields.iter().filter(|f| !f.optional).map(|f| f.name);
        let needed: Vec<&str> = needed.collect();
        let mut out = json!({ "type": "object", "properties": all, "additionalProperties": false });
        if !needed.is_empty() {
            out["required"] = needed.into();
        }
        out
    }

    /// What it changes, for whoever wants to know before calling it: `nothing`, `view` (what is open, played, driven or looked at), or `project` (the
    /// ghosts, runs and lines).
    pub fn changes(&self) -> &'static str {
        use CommandKind as K;
        match (self.name, self.kind) {
            ("calls.cancel" | "jobs.cancel" | "events.subscribe" | "video.export", _)
            | (_, K::Query) => "nothing",
            // Which tries of a training are seen, and how: no part of the project, and not undone.
            ("tracks.open" | "crowds.open" | "crowds.set" | "crowds.remove", _) => "view",
            // What is kept of a drive is a ghost.
            ("drive.stop" | "drive.restart" | "drive.keep_last" | "drive.bring_back", _) => {
                "project"
            }
            (_, K::View | K::Drive) => "view",
            (_, K::Edit | K::Job | K::Run | K::Undo) => "project",
        }
    }

    /// Whether `edit.undo` takes back what it changes in the project.
    pub fn can_be_undone(&self) -> bool {
        self.changes() == "project"
            && self.kind != CommandKind::Undo
            && !matches!(
                self.name,
                "timeline.close"
                    | "build.new"
                    | "build.copy"
                    | "build.solve"
                    | "build.import"
                    | "build.import_nations"
                    | "own.new"
            )
    }

    /// What it does, on one line.
    pub fn words(&self) -> String {
        self.doc.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Whether it can say what it would do ([`crate::Options::dry_run`]).
    pub fn has_dry_run(&self) -> bool {
        self.kind == CommandKind::Edit || self.fields.iter().any(|f| f.name == "to")
    }
}

/// Makes, for each entry, a struct with the parameters, and a table `$table` with the name and documentation of all. Only the two
/// macros below use it.
macro_rules! describe {
    ($table:ident $of_the_host:literal: $(
        $(#[doc = $doc:literal])+
        $kind:ident $name:ident = $text:literal {
            $( $(#[doc = $fdoc:literal])+ $field:ident : $ty:ty ),* $(,)?
        }
        optional {
            $( $(#[doc = $odoc:literal])+ $opt:ident : $oty:ty ),* $(,)?
        }
    )+) => {
        $(
            $(#[doc = $doc])+
            #[derive(Clone, Debug, serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            pub struct $name {
                $( $(#[doc = $fdoc])+ pub $field: $ty, )*
                $( $(#[doc = $odoc])+ #[serde(default)] pub $opt: $oty, )*
            }

            impl $name {
                /// With what it cannot do without, and everything else left out. The rest is written before it:
                /// `GhostsSet { shown: true.into(), ..GhostsSet::of(Medal::Gold) }`.
                pub fn of($($field: impl Into<$ty>),*) -> Self {
                    Self {
                        $($field: $field.into(),)*
                        $($opt: Default::default(),)*
                    }
                }
            }
        )+
        pub(crate) const $table: &[$crate::registry::Spec] = &[$(
            $crate::registry::Spec {
                name: $text,
                kind: $crate::registry::CommandKind::$kind,
                doc: concat!($($doc),+),
                fields: &[
                    $( $crate::registry::FieldSpec {
                        name: stringify!($field), doc: concat!($($fdoc),+), optional: false,
                        schema: <$ty as $crate::shape::Shape>::schema, visit: <$ty as $crate::shape::Shape>::visit,
                    }, )*
                    $( $crate::registry::FieldSpec {
                        name: stringify!($opt), doc: concat!($($odoc),+), optional: true,
                        schema: <$oty as $crate::shape::Shape>::schema, visit: <$oty as $crate::shape::Shape>::visit,
                    }, )*
                ],
                of_the_host: $of_the_host,
            },
        )+];
    };
}

/// The commands: besides their structs and table, the enum of everything that is sent, and how each kind is run. The kind decides what
/// the command gets to change.
macro_rules! commands {
    ($(
        $(#[doc = $doc:literal])+
        $kind:ident $name:ident = $text:literal { $($need:tt)* } optional { $($opt:tt)* }
    )+) => {
        $crate::registry::describe! { COMMANDS false: $(
            $(#[doc = $doc])+
            $kind $name = $text { $($need)* } optional { $($opt)* }
        )+ }

        /// A command as a view sends it.
        #[derive(Clone, Debug)]
        pub enum Command { $($name($name),)+ }

        $(impl From<$name> for Command {
            fn from(c: $name) -> Self { Self::$name(c) }
        })+

        impl Command {
            pub(crate) fn run(
                self, s: &mut $crate::session::Session, by: $crate::history::By,
            ) -> Result<(), $crate::error::Error> {
                match self { $(Self::$name(c) => commands!(@run $kind s c by).map(drop),)+ }
            }
        }

        /// Runs a command by its name; `None` if there is none.
        pub(crate) fn call_command(
            s: &mut $crate::session::Session, by: $crate::history::By, name: &str, params: serde_json::Value,
        ) -> Option<Result<serde_json::Value, $crate::error::Error>> {
            Some(match name {
                $($text => $crate::commands::read::<$name>(params)
                    .and_then(|c| commands!(@run $kind s c by))
                    .and_then($crate::commands::write),)+
                _ => return None,
            })
        }
    };
    (@run Edit $s:ident $c:ident $by:ident) => { $s.run_edit($c, $by) };
    (@run View $s:ident $c:ident $by:ident) => { $s.run_view($c, $by) };
    (@run Job $s:ident $c:ident $by:ident) => { $s.run_start($c, $by) };
    (@run Drive $s:ident $c:ident $by:ident) => { $c.run($s, $by) };
    (@run Run $s:ident $c:ident $by:ident) => { $c.run($s, $by) };
    (@run Undo $s:ident $c:ident $by:ident) => { $c.run($s, $by) };
}

/// The queries: besides their structs and table, the lookup by name.
macro_rules! queries {
    ($(
        $(#[doc = $doc:literal])+
        $kind:ident $name:ident = $text:literal { $($need:tt)* } optional { $($opt:tt)* }
    )+) => {
        $crate::registry::describe! { QUERIES false: $(
            $(#[doc = $doc])+
            $kind $name = $text { $($need)* } optional { $($opt)* }
        )+ }

        pub(crate) fn call_query(
            s: &$crate::session::Session, name: &str, params: serde_json::Value,
        ) -> Option<Result<serde_json::Value, $crate::error::Error>> {
            Some(match name {
                $($text => $crate::commands::read::<$name>(params)
                    .and_then(|q| q.get(s))
                    .and_then($crate::commands::write),)+
                _ => return None,
            })
        }
    };
}

/// What whoever holds the session does itself: only their structs and table.
macro_rules! of_the_host {
    ($(
        $(#[doc = $doc:literal])+
        $kind:ident $name:ident = $text:literal { $($need:tt)* } optional { $($opt:tt)* }
    )+) => {
        $crate::registry::describe! { HOST true: $(
            $(#[doc = $doc])+
            $kind $name = $text { $($need)* } optional { $($opt)* }
        )+ }
    };
}

pub(crate) use {commands, describe, of_the_host, queries};
