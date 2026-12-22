//! The `Track` table of a scene or prebuild (`docs/formats/tracks.md` §2): rows, defaults, order effects, and the
//! fail-closed checks of §3.6 that do not need the catalog.

use super::TrackError;
use super::source::TimeOfDay;
use crate::lua::{Evaluated, TableId, Value};
use crate::pieces::Environment;
use crate::pieces::lua_read::{Fields, MAX_FIELDS};

/// `RaceTrack::pieces` holds 127; the packed format stores at most 127 (§2.4).
pub const MAX_PIECES: usize = 127;
/// Rows of a `Track` table read at most (header rows may repeat; the ROM has at most 130).
pub const MAX_ROWS: usize = 1024;
/// Slots (array part + hash nodes) a row's table may have. Checked before a row is scanned: rows can share one
/// table, so an oversized one would otherwise be scanned once per row. The ROM's `Track` rows have at most 8; the
/// progression rows, read under the same cap, have nine fields.
pub const MAX_ROW_SLOTS: usize = 64;
/// The grid is 20 cells on each axis (§3.4).
pub const GRID_SIZE: u8 = 20;
/// `authorName` keeps 9 characters (`snprintf(authorName, 10, ...)`, §2.2).
pub const AUTHOR_NAME_LEN: usize = 9;

/// A row type (§2.1). Only these six names, spelled exactly, are accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowType {
    TrackPiece,
    Environment,
    TimeOfDay,
    AuthorTime,
    AuthorName,
    LapCount,
}

impl RowType {
    pub const ALL: [RowType; 6] = [
        RowType::TrackPiece,
        RowType::Environment,
        RowType::TimeOfDay,
        RowType::AuthorTime,
        RowType::AuthorName,
        RowType::LapCount,
    ];

    pub fn name(self) -> &'static str {
        match self {
            RowType::TrackPiece => "TrackPiece",
            RowType::Environment => "Environment",
            RowType::TimeOfDay => "TimeOfDay",
            RowType::AuthorTime => "AuthorTime",
            RowType::AuthorName => "AuthorName",
            RowType::LapCount => "LapCount",
        }
    }

    /// Fields of the row, `[1]` included: 6 for `TrackPiece`, 2 for the others.
    pub fn field_count(self) -> usize {
        if self == RowType::TrackPiece { 6 } else { 2 }
    }
}

/// One `TrackPiece` row as read. [`super::place`] rejects a row whose `id`, `rotation` or `cell` is not what `raw`
/// gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PieceRow {
    /// Position of the row in the walk (0-based, over all rows).
    pub row: usize,
    /// `(u32)(id >> 12)`, checked 1..=255.
    pub id: u8,
    /// `(u8)(rot >> 12)`, checked 0..=3.
    pub rotation: u8,
    /// The five numbers `[2]..[6]`: id, rotation, gx, gy, gz (fx32 raw; the last three in grid cells).
    pub raw: [i32; 5],
    /// gx, gy, gz in grid cells: whole numbers 0..19 (fractional or out-of-range cells are rejected).
    pub cell: [u8; 3],
    /// `TrackInfo::environment` when the row was read (it picks the Y offset, §2.3).
    pub environment_at_row: Environment,
}

/// The `Track` table read as `trackLoaderLoadTrack` reads it into a fresh `TrackInfo` (§2.2, §2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackTable {
    /// Row types in walk order.
    pub rows: Vec<RowType>,
    /// The last `Environment` row's value, or the default Stadium.
    pub environment: Environment,
    pub has_environment_row: bool,
    /// The last `TimeOfDay` row's value, or the default `day` (`TrackInfo::TrackInfo`).
    pub time_of_day: TimeOfDay,
    pub has_time_of_day_row: bool,
    /// The last `AuthorTime` row's value (fx32 raw, seconds); `None` without a row (`TrackInfo::authorTime` stays 0).
    pub author_time: Option<i32>,
    /// The last `AuthorName` row's bytes, cut to 9 (`None` without a row; the ROM has none).
    pub author_name: Option<Vec<u8>>,
    /// The last `LapCount` row's value (checked 1..=255), or the default 1.
    pub lap_count: u8,
    pub has_lap_count_row: bool,
    /// The `TrackPiece` rows in file (walk) order.
    pub pieces: Vec<PieceRow>,
}

impl PieceRow {
    /// Whether `id`, `rotation` and `cell` are what [`read_track_table`] makes of `raw`.
    pub(super) fn matches_raw(&self) -> bool {
        let [id, rotation, x, y, z] = self.raw;
        self.id >= 1
            && id >> 12 == i32::from(self.id)
            && self.rotation <= 3
            && rotation >> 12 == i32::from(self.rotation)
            && [x, y, z]
                .iter()
                .zip(self.cell)
                .all(|(&r, c)| c < GRID_SIZE && r == i32::from(c) << 12)
    }
}

impl TrackTable {
    /// `TrackInfo::authorTime`: the row's value, else 0 (fx32 raw, seconds).
    pub fn author_time_or_zero(&self) -> i32 {
        self.author_time.unwrap_or(0)
    }

    /// Whether some piece row comes before the last `Environment` row (it then got another environment's Y
    /// offset, §2.3).
    pub fn has_piece_before_environment(&self) -> bool {
        self.pieces
            .iter()
            .any(|p| p.environment_at_row != self.environment)
    }
}

/// A key for messages: a long string key is cut (`quote_display_short`).
pub(super) fn short_key(ev: &Evaluated, k: Value) -> String {
    match k {
        Value::String(s) => crate::lua::quote_display_short(ev.str(s)),
        Value::Number(n) => crate::lua::fx32_decimal(n),
        other => other.type_name().to_owned(),
    }
}

/// A row's fields, with its table's size ([`MAX_ROW_SLOTS`]) checked before it is scanned and its keys before a
/// message could quote a long one.
pub(super) fn row_fields(ev: &Evaluated, t: TableId) -> Result<Fields, String> {
    let slots = ev
        .table(t)
        .map_or(0, |t| t.array_size().saturating_add(t.node_count()));
    if slots > MAX_ROW_SLOTS {
        return Err(format!(
            "row table has {slots} slots (at most {MAX_ROW_SLOTS} are accepted)"
        ));
    }
    for (k, _) in ev.entries(t) {
        let ok = matches!(k, Value::Number(n) if n & 0xFFF == 0
            && usize::try_from(n >> 12).is_ok_and(|i| (1..=MAX_FIELDS).contains(&i)));
        if !ok {
            return Err(format!(
                "entry has key {} (only [1]..[{MAX_FIELDS}] are accepted)",
                short_key(ev, k)
            ));
        }
    }
    Fields::read(ev, t)
}

struct Ctx<'a> {
    path: &'a str,
    ev: &'a Evaluated,
}

impl Ctx<'_> {
    fn err(&self, at: impl Into<String>, reason: impl Into<String>) -> TrackError {
        TrackError::Schema {
            path: self.path.to_owned(),
            at: at.into(),
            reason: reason.into(),
        }
    }
}

/// A number field: must be a number (the game's `getNumber` would read nil as 0 and convert strings; the ROM
/// has neither, so both are rejected).
fn number(ctx: &Ctx<'_>, f: &Fields, i: usize, at: &str) -> Result<i32, TrackError> {
    match f.get(i) {
        Value::Number(n) => Ok(n),
        other => Err(ctx.err(
            at,
            format!("[{i}] is a {}, expected a number", other.type_name()),
        )),
    }
}

/// The value `>> 12` must lie in `lo..=hi`.
fn shifted_in(
    ctx: &Ctx<'_>,
    raw: i32,
    lo: i32,
    hi: i32,
    what: &str,
    at: &str,
) -> Result<i32, TrackError> {
    let v = raw >> 12;
    if (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(ctx.err(
            at,
            format!("{what} {} (raw {raw}) is outside {lo}..{hi}", v),
        ))
    }
}

fn row_type(ctx: &Ctx<'_>, f: &Fields, at: &str) -> Result<RowType, TrackError> {
    let s = f
        .string(ctx.ev, 1)
        .map_err(|r| ctx.err(at, format!("row type: {r}")))?;
    RowType::ALL
        .into_iter()
        .find(|t| t.name().as_bytes() == s)
        .ok_or_else(|| {
            ctx.err(
                at,
                format!(
                    "row type {} is not one of TrackPiece, Environment, TimeOfDay, AuthorTime, AuthorName, \
                     LapCount",
                    crate::lua::quote_display_short(s)
                ),
            )
        })
}

/// Reads global `Track` of an evaluated chunk (§2). `path` names the chunk in errors.
///
/// # Errors
/// [`TrackError::Schema`] for a missing or malformed table or row and for every check of §3.6 that needs no
/// catalog; [`TrackError::Limit`] for more than [`MAX_ROWS`] rows or [`MAX_PIECES`] pieces (checked before the
/// row is stored).
pub fn read_track_table(ev: &Evaluated, path: &str) -> Result<TrackTable, TrackError> {
    let ctx = Ctx { path, ev };
    let track: TableId = match ev.global(b"Track") {
        Some(Value::Table(t)) => t,
        Some(other) => {
            return Err(ctx.err(
                "Track",
                format!("is a {}, expected a table", other.type_name()),
            ));
        }
        None => return Err(ctx.err("Track", "is missing (no Track table)")),
    };
    let mut out = TrackTable {
        rows: Vec::new(),
        environment: Environment::Stadium,
        has_environment_row: false,
        time_of_day: TimeOfDay::Day,
        has_time_of_day_row: false,
        author_time: None,
        author_name: None,
        lap_count: 1,
        has_lap_count_row: false,
        pieces: Vec::new(),
    };
    for (index, (k, v)) in ev.entries(track).enumerate() {
        if index >= MAX_ROWS {
            return Err(TrackError::Limit {
                path: path.to_owned(),
                what: "Track rows",
                limit: MAX_ROWS,
            });
        }
        let at = format!("Track[{}]", short_key(ev, k));
        let Value::Table(row) = v else {
            return Err(ctx.err(&at, format!("row is a {}, expected a table", v.type_name())));
        };
        let f = row_fields(ev, row).map_err(|r| ctx.err(&at, r))?;
        let ty = row_type(&ctx, &f, &at)?;
        // Exactly [1]..[n], no holes, nothing after.
        let n = ty.field_count();
        for i in 1..=MAX_FIELDS {
            let present = !f.get(i).is_nil();
            if present != (i <= n) {
                return Err(ctx.err(
                    &at,
                    format!("a {} row has exactly {n} fields [1]..[{n}]", ty.name()),
                ));
            }
        }
        match ty {
            RowType::TrackPiece => {
                if out.pieces.len() >= MAX_PIECES {
                    return Err(TrackError::Limit {
                        path: path.to_owned(),
                        what: "TrackPiece rows",
                        limit: MAX_PIECES,
                    });
                }
                let mut raw = [0i32; 5];
                for (i, r) in raw.iter_mut().enumerate() {
                    *r = number(&ctx, &f, i + 2, &at)?;
                }
                let id = shifted_in(&ctx, raw[0], 1, 255, "piece id", &at)?;
                let rotation = shifted_in(&ctx, raw[1], 0, 3, "rotation", &at)?;
                let mut cell = [0u8; 3];
                for (c, (&r, axis)) in cell.iter_mut().zip(raw[2..].iter().zip(["x", "y", "z"])) {
                    if r & 0xFFF != 0 {
                        return Err(ctx.err(
                            &at,
                            format!(
                                "grid {axis} {} is not a whole number",
                                crate::lua::fx32_decimal(r)
                            ),
                        ));
                    }
                    *c = u8::try_from(r >> 12)
                        .ok()
                        .filter(|&v| v < GRID_SIZE)
                        .ok_or_else(|| {
                            ctx.err(&at, format!("grid {axis} {} is outside 0..19", r >> 12))
                        })?;
                }
                out.pieces.push(PieceRow {
                    row: index,
                    id: id as u8,
                    rotation: rotation as u8,
                    raw,
                    cell,
                    environment_at_row: out.environment,
                });
            }
            RowType::Environment => {
                let raw = number(&ctx, &f, 2, &at)?;
                let e = shifted_in(&ctx, raw, 0, 2, "environment", &at)?;
                out.environment =
                    Environment::from_index(i64::from(e)).unwrap_or(Environment::Stadium);
                out.has_environment_row = true;
            }
            RowType::TimeOfDay => {
                let raw = number(&ctx, &f, 2, &at)?;
                let t = shifted_in(&ctx, raw, 0, 2, "time of day", &at)?;
                out.time_of_day = TimeOfDay::from_index(i64::from(t)).unwrap_or(TimeOfDay::Day);
                out.has_time_of_day_row = true;
            }
            RowType::AuthorTime => {
                out.author_time = Some(number(&ctx, &f, 2, &at)?);
            }
            RowType::AuthorName => {
                let s = f
                    .string(ev, 2)
                    .map_err(|r| ctx.err(&at, format!("author name: {r}")))?;
                // snprintf(.., 10, "%s", s): up to the first NUL, at most 9 bytes.
                let s = s.split(|&b| b == 0).next().unwrap_or(&[]);
                out.author_name = Some(s.iter().copied().take(AUTHOR_NAME_LEN).collect());
            }
            RowType::LapCount => {
                let raw = number(&ctx, &f, 2, &at)?;
                let n = shifted_in(&ctx, raw, 1, 255, "lap count", &at)?;
                out.lap_count = n as u8;
                out.has_lap_count_row = true;
            }
        }
        out.rows.push(ty);
    }
    Ok(out)
}
