//! What is known about every command, and the macros that make it, the structs and the lookup by name out of one description of each.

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
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub name: &'static str,
    pub kind: CommandKind,
    pub doc: &'static str,
    pub fields: &'static [FieldSpec],
}

/// Makes, for each entry, a struct with the parameters, and a table `$table` with the name and documentation of all. Only the two
/// macros below use it.
macro_rules! describe {
    ($table:ident: $(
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
                    }, )*
                    $( $crate::registry::FieldSpec {
                        name: stringify!($opt), doc: concat!($($odoc),+), optional: true,
                    }, )*
                ],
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
        $crate::registry::describe! { COMMANDS: $(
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
    (@run Undo $s:ident $c:ident $by:ident) => { $s.run_undo($c, $by) };
}

/// The queries: besides their structs and table, the lookup by name.
macro_rules! queries {
    ($(
        $(#[doc = $doc:literal])+
        $kind:ident $name:ident = $text:literal { $($need:tt)* } optional { $($opt:tt)* }
    )+) => {
        $crate::registry::describe! { QUERIES: $(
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

pub(crate) use {commands, describe, queries};
