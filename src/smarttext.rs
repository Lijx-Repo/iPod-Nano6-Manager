//! Smart playlist rules written as text, for the command line and the C API.
//!
//! A rule is `<field> <operator> <value>`; keywords are case-insensitive:
//!
//! - Text (`title`, `album`, `artist`, `album-artist`, `genre`, `composer`, `comment`,
//!   `file-kind`): `is`, `is-not`, `contains`, `does-not-contain`, `starts-with`,
//!   `does-not-start-with`, `ends-with`, `does-not-end-with`. E.g. `artist contains Uematsu`.
//! - Numbers (`year`, `track`, `disc`, `bitrate` in kbps, `sample-rate` in Hz, `size` in MB,
//!   `bytes`, `duration` in seconds, `duration-ms`, `plays`, `skips`, `stars` from 0 to 5,
//!   `rating` from 0 to 100): `=`, `!=`, `>`, `>=`, `<`, `<=`, `between A and B`,
//!   `not-between A and B`. E.g. `stars >= 4`, `year between 1990 and 1999`.
//! - Dates (`added`, `modified`, `last-played`, `last-skipped`):
//!   `in-the-last N days|weeks|months`, `not-in-the-last …`, `before YYYY-MM-DD`,
//!   `after YYYY-MM-DD`, `between D and D`, `not-between D and D`.
//!   E.g. `added in-the-last 30 days`.
//! - `compilation`, `not-compilation`.
//! - `kind is music|audiobook|podcast` (or several separated by commas), `kind is-not …`.
//! - `in-playlist <playlist>`, `not-in-playlist <playlist>` (name or id).
//!
//! A limit is `N songs|minutes|hours|mb|gb [order]`, where the order is `random` (the
//! default), `title`, `album`, `artist`, `genre`, `most-recently-added`,
//! `least-recently-added`, `most-played`, `least-played`, `most-recently-played`,
//! `least-recently-played`, `highest-rated` or `lowest-rated`. E.g. `25 songs most-played`.

use crate::audio::MediaKind;
use crate::smart::*;
use crate::{Error, Result};

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

fn bad<T>(msg: String) -> Result<T> {
    Err(Error::Format(msg))
}

const TEXT_FIELDS: [(&str, TextField); 8] = [
    ("title", TextField::Title),
    ("album", TextField::Album),
    ("artist", TextField::Artist),
    ("album-artist", TextField::AlbumArtist),
    ("genre", TextField::Genre),
    ("composer", TextField::Composer),
    ("comment", TextField::Comment),
    ("file-kind", TextField::Kind),
];
const TEXT_OPS: [(&str, TextOp); 8] = [
    ("is", TextOp::Is),
    ("is-not", TextOp::IsNot),
    ("contains", TextOp::Contains),
    ("does-not-contain", TextOp::DoesNotContain),
    ("starts-with", TextOp::StartsWith),
    ("does-not-start-with", TextOp::DoesNotStartWith),
    ("ends-with", TextOp::EndsWith),
    ("does-not-end-with", TextOp::DoesNotEndWith),
];
/// (name, field, multiplier for the written value)
const NUM_FIELDS: [(&str, NumField, u64); 13] = [
    ("year", NumField::Year, 1),
    ("track", NumField::TrackNumber, 1),
    ("disc", NumField::DiscNumber, 1),
    ("bitrate", NumField::Bitrate, 1),
    ("sample-rate", NumField::SampleRate, 1),
    ("size", NumField::Size, 1 << 20),
    ("bytes", NumField::Size, 1),
    ("duration", NumField::Duration, 1000),
    ("duration-ms", NumField::Duration, 1),
    ("plays", NumField::PlayCount, 1),
    ("skips", NumField::SkipCount, 1),
    ("stars", NumField::Rating, 20),
    ("rating", NumField::Rating, 1),
];
const NUM_OPS: [(&str, NumOp); 6] = [
    ("=", NumOp::Is),
    ("!=", NumOp::IsNot),
    (">", NumOp::GreaterThan),
    ("<=", NumOp::NotGreaterThan),
    ("<", NumOp::LessThan),
    (">=", NumOp::NotLessThan),
];
const DATE_FIELDS: [(&str, DateField); 4] = [
    ("added", DateField::Added),
    ("modified", DateField::Modified),
    ("last-played", DateField::LastPlayed),
    ("last-skipped", DateField::LastSkipped),
];
const UNITS: [(&str, TimeUnit); 6] = [
    ("days", TimeUnit::Days),
    ("day", TimeUnit::Days),
    ("weeks", TimeUnit::Weeks),
    ("week", TimeUnit::Weeks),
    ("months", TimeUnit::Months),
    ("month", TimeUnit::Months),
];
const KINDS: [(&str, MediaKind); 3] = [("music", MediaKind::Music), ("audiobook", MediaKind::Audiobook), ("podcast", MediaKind::Podcast)];
const LIMIT_KINDS: [(&str, LimitKind); 8] = [
    ("songs", LimitKind::Songs),
    ("song", LimitKind::Songs),
    ("minutes", LimitKind::Minutes),
    ("minute", LimitKind::Minutes),
    ("hours", LimitKind::Hours),
    ("hour", LimitKind::Hours),
    ("mb", LimitKind::Megabytes),
    ("gb", LimitKind::Gigabytes),
];
const ORDERS: [(&str, LimitOrder); 13] = [
    ("random", LimitOrder::Random),
    ("title", LimitOrder::Title),
    ("album", LimitOrder::Album),
    ("artist", LimitOrder::Artist),
    ("genre", LimitOrder::Genre),
    ("most-recently-added", LimitOrder::MostRecentlyAdded),
    ("least-recently-added", LimitOrder::LeastRecentlyAdded),
    ("most-played", LimitOrder::MostPlayed),
    ("least-played", LimitOrder::LeastPlayed),
    ("most-recently-played", LimitOrder::MostRecentlyPlayed),
    ("least-recently-played", LimitOrder::LeastRecentlyPlayed),
    ("highest-rated", LimitOrder::HighestRating),
    ("lowest-rated", LimitOrder::LowestRating),
];

fn find<T: Copy>(table: &[(&str, T)], key: &str) -> Option<T> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}
fn name_of<T: PartialEq>(table: &[(&'static str, T)], v: &T) -> &'static str {
    table.iter().find(|(_, x)| x == v).map(|(k, _)| *k).unwrap_or("?")
}

fn number(s: &str) -> Result<u64> {
    s.parse::<u64>().or_else(|_| bad(format!("'{s}' is not a number")))
}

/// YYYY-MM-DD (local time) → Unix seconds at the start of that day.
fn date(s: &str) -> Result<i64> {
    let p: Vec<&str> = s.split('-').collect();
    let n = |x: &str| x.parse::<i64>().ok();
    let (Some(y), Some(m), Some(d)) = (p.first().and_then(|x| n(x)), p.get(1).and_then(|x| n(x)), p.get(2).and_then(|x| n(x))) else {
        return bad(format!("'{s}' is not a YYYY-MM-DD date"));
    };
    if p.len() != 3 || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return bad(format!("'{s}' is not a YYYY-MM-DD date"));
    }
    // Civil date → days since 1970 (Howard Hinnant's algorithm).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Ok(crate::localtime::local_to_utc(days * 86_400))
}

/// Unix seconds → YYYY-MM-DD in local time.
fn show_date(t: i64) -> String {
    let days = crate::localtime::utc_to_local(t).div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `A and B` → (A, B)
fn pair<'a>(words: &[&'a str]) -> Result<(&'a str, &'a str)> {
    match words {
        [a, and, b] if norm(and) == "and" => Ok((a, b)),
        _ => bad("expected '<value> and <value>'".into()),
    }
}

impl Rule {
    /// Reads a rule written as text (see the module docs). `playlist` turns a playlist name
    /// or id into its id, for `in-playlist`.
    pub fn parse(text: &str, playlist: &dyn Fn(&str) -> Result<u64>) -> Result<Rule> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let Some(first) = words.first() else { return bad("empty rule".into()) };
        let field = norm(first);
        let op = words.get(1).map(|w| norm(w)).unwrap_or_default();
        let rest = words.get(2..).unwrap_or(&[]);
        let value = rest.join(" ");
        let value = value.trim_matches('"');

        match field.as_str() {
            "compilation" if words.len() == 1 => return Ok(Rule::Compilation(true)),
            "not-compilation" if words.len() == 1 => return Ok(Rule::Compilation(false)),
            "in-playlist" | "not-in-playlist" => {
                let name = words[1..].join(" ");
                if name.is_empty() {
                    return bad(format!("{field} needs a playlist"));
                }
                return Ok(Rule::Playlist { id: playlist(name.trim_matches('"'))?, negate: field == "not-in-playlist" });
            }
            "kind" => {
                let negate = match op.as_str() {
                    "is" => false,
                    "is-not" => true,
                    _ => return bad("kind: use 'is' or 'is-not'".into()),
                };
                let mut kinds = 0;
                for k in value.split(',') {
                    kinds |= find(&KINDS, &norm(k))
                        .ok_or_else(|| Error::Format(format!("kind '{k}': music, audiobook or podcast")))?
                        .code();
                }
                return Ok(Rule::MediaKind { kinds, negate });
            }
            _ => {}
        }
        if let Some(f) = find(&TEXT_FIELDS, &field) {
            let op = find(&TEXT_OPS, &op).ok_or_else(|| Error::Format(format!("{field}: unknown operator '{op}'")))?;
            return Ok(Rule::Text { field: f, op, value: value.to_owned() });
        }
        if let Some((_, f, mul)) = NUM_FIELDS.iter().find(|(k, ..)| *k == field) {
            let v = |s: &str| -> Result<u64> { Ok(number(s)? * mul) };
            return match op.as_str() {
                "between" | "not-between" => {
                    let (a, b) = pair(rest)?;
                    Ok(Rule::NumberRange { field: *f, from: v(a)?, to: v(b)?, negate: op == "not-between" })
                }
                _ => {
                    let o = find(&NUM_OPS, &op).ok_or_else(|| Error::Format(format!("{field}: unknown operator '{op}'")))?;
                    match rest {
                        [x] => Ok(Rule::Number { field: *f, op: o, value: v(x)? }),
                        _ => bad(format!("{field} {op}: missing number")),
                    }
                }
            };
        }
        if let Some(f) = find(&DATE_FIELDS, &field) {
            return match op.as_str() {
                "in-the-last" | "not-in-the-last" => match rest {
                    [n, u] => Ok(Rule::InTheLast {
                        field: f,
                        amount: u32::try_from(number(n)?).or_else(|_| bad(format!("'{n}' is too large")))?,
                        unit: find(&UNITS, &norm(u)).ok_or_else(|| Error::Format(format!("'{u}': days, weeks or months")))?,
                        negate: op.starts_with("not-"),
                    }),
                    _ => bad(format!("{field} {op}: expected '<number> days|weeks|months'")),
                },
                "before" | "after" => match rest {
                    [d] if op == "before" => Ok(Rule::Date { field: f, op: NumOp::LessThan, value: date(d)? }),
                    [d] => Ok(Rule::Date { field: f, op: NumOp::GreaterThan, value: date(d)? + 86_399 }),
                    _ => bad(format!("{field} {op}: missing date")),
                },
                "between" | "not-between" => {
                    let (a, b) = pair(rest)?;
                    Ok(Rule::DateRange { field: f, from: date(a)?, to: date(b)? + 86_399, negate: op == "not-between" })
                }
                _ => bad(format!("{field}: unknown operator '{op}'")),
            };
        }
        bad(format!("unknown field '{first}'"))
    }

    /// The rule as text, in the same form [`Rule::parse`] reads. `playlist` gives a
    /// playlist's name from its id.
    pub fn describe(&self, playlist: &dyn Fn(u64) -> String) -> String {
        match self {
            Rule::Text { field, op, value } => {
                format!("{} {} {value}", name_of(&TEXT_FIELDS, field), name_of(&TEXT_OPS, op))
            }
            Rule::Number { field, op, value } => {
                let (name, v) = num_name(*field, &[*value]);
                format!("{name} {} {}", name_of(&NUM_OPS, op), v[0])
            }
            Rule::NumberRange { field, from, to, negate } => {
                let (name, v) = num_name(*field, &[*from, *to]);
                format!("{name} {} {} and {}", if *negate { "not-between" } else { "between" }, v[0], v[1])
            }
            Rule::Date { field, op, value } => {
                let f = name_of(&DATE_FIELDS, field);
                match op {
                    NumOp::LessThan => format!("{f} before {}", show_date(*value)),
                    NumOp::GreaterThan => format!("{f} after {}", show_date(*value)),
                    _ => format!("{f} {} {}", name_of(&NUM_OPS, op), show_date(*value)),
                }
            }
            Rule::DateRange { field, from, to, negate } => format!(
                "{} {} {} and {}",
                name_of(&DATE_FIELDS, field),
                if *negate { "not-between" } else { "between" },
                show_date(*from),
                show_date(*to)
            ),
            Rule::InTheLast { field, amount, unit, negate } => format!(
                "{} {}in-the-last {amount} {}",
                name_of(&DATE_FIELDS, field),
                if *negate { "not-" } else { "" },
                match unit {
                    TimeUnit::Days => "days",
                    TimeUnit::Weeks => "weeks",
                    TimeUnit::Months => "months",
                }
            ),
            Rule::Compilation(true) => "compilation".into(),
            Rule::Compilation(false) => "not-compilation".into(),
            Rule::MediaKind { kinds, negate } => {
                let names: Vec<&str> = KINDS.iter().filter(|(_, k)| kinds & k.code() != 0).map(|(n, _)| *n).collect();
                let known = KINDS.iter().fold(0, |a, (_, k)| a | k.code());
                let mut s = names.join(",");
                if kinds & !known != 0 {
                    s = format!("{s}{}(others {:#x})", if s.is_empty() { "" } else { "," }, kinds & !known);
                }
                format!("kind {} {s}", if *negate { "is-not" } else { "is" })
            }
            Rule::Playlist { id, negate } => format!("{}in-playlist {}", if *negate { "not-" } else { "" }, playlist(*id)),
            Rule::Other { field, action, .. } => format!("(rule ipodkit does not understand: field {field:#x}, action {action:#x})"),
        }
    }
}

/// Field name and values in the most convenient units that can be read back.
fn num_name(field: NumField, vals: &[u64]) -> (&'static str, Vec<u64>) {
    NUM_FIELDS
        .iter()
        .filter(|(_, f, _)| *f == field)
        .rev()
        .max_by_key(|(_, _, mul)| if vals.iter().all(|v| v % mul == 0) { *mul } else { 0 })
        .map(|(n, _, mul)| (*n, vals.iter().map(|v| v / mul).collect()))
        .unwrap()
}

impl Limit {
    /// Reads a limit: `N songs|minutes|hours|mb|gb [order]`.
    pub fn parse(text: &str) -> Result<Limit> {
        let w: Vec<String> = text.split_whitespace().map(norm).collect();
        let (value, kind, order) = match w.as_slice() {
            [n, k] => (n, k, "random"),
            [n, k, o] => (n, k, o.as_str()),
            _ => return bad("limit: '<number> songs|minutes|hours|mb|gb [order]'".into()),
        };
        let value = u32::try_from(number(value)?).or_else(|_| bad("limit too large".into()))?;
        Ok(Limit {
            value,
            kind: find(&LIMIT_KINDS, kind).ok_or_else(|| Error::Format(format!("limit in '{kind}': songs, minutes, hours, mb or gb")))?,
            order: find(&ORDERS, order).ok_or_else(|| Error::Format(format!("unknown order '{order}'")))?,
        })
    }

    pub fn describe(&self) -> String {
        format!("{} {} {}", self.value, name_of(&LIMIT_KINDS, &self.kind), name_of(&ORDERS, &self.order))
    }
}

impl SmartRules {
    /// The rules as text, one per line: `match all`/`match any`, the rules and `limit: …`.
    pub fn describe(&self, playlist: &dyn Fn(u64) -> String) -> String {
        let mut s = String::new();
        if self.rules.is_empty() {
            s += "all songs\n";
        } else {
            s += match self.matching {
                Match::All => "match all:\n",
                Match::Any => "match any:\n",
            };
            for r in &self.rules {
                s += &format!("  {}\n", r.describe(playlist));
            }
        }
        if let Some(l) = &self.limit {
            s += &format!("limit: {}\n", l.describe());
        }
        s
    }
}
