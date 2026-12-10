//! Smart playlists: songs chosen by rules (artist contains…, rating ≥…, added in the last
//! 30 days…), with an optional limit (25 songs, 2 hours…).
//!
//! The rules are stored in iTunesCDB the same way iTunes and libgpod do it: mhod 50
//! (settings) and mhod 51 ("SLst" block, big endian). This library computes the matching
//! songs and writes them as in a regular playlist (mhips and `item_to_container`), which is
//! what the iPod shows. They do not update themselves: [`Ipod::refresh_smart_playlists`]
//! recomputes them (after adding songs, or after listening if there are play-count rules).

use crate::add::{child_text, dataset_list, hu32, hu64, mhod_type, random_u64, set_u32, sort_key};
use crate::itunesdb::{mac_to_unix, unix_to_mac};
use crate::playlist::{any_lists, is_smart, now_dates, renumber_items, MhipMaker, PLAYLIST_SETS};
use crate::tree::{Body, Chunk};
use crate::{fmt_err, Error, Ipod, Result};
use rusqlite::params;
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------- rules

/// Text fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextField {
    Title,
    Album,
    Artist,
    AlbumArtist,
    Genre,
    Composer,
    Comment,
    /// File type description, as stored on the device (e.g. "Archivo de audio MPEG").
    Kind,
}

/// Numeric fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumField {
    Year,
    TrackNumber,
    DiscNumber,
    /// kbps.
    Bitrate,
    /// Hz.
    SampleRate,
    /// Bytes.
    Size,
    /// Duration in milliseconds.
    Duration,
    PlayCount,
    SkipCount,
    /// 0-100 (20 per star).
    Rating,
}

/// Date fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateField {
    Added,
    Modified,
    LastPlayed,
    LastSkipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOp {
    Is,
    IsNot,
    Contains,
    DoesNotContain,
    StartsWith,
    DoesNotStartWith,
    EndsWith,
    DoesNotEndWith,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumOp {
    Is,
    IsNot,
    GreaterThan,
    NotGreaterThan,
    LessThan,
    NotLessThan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeUnit {
    Days,
    Weeks,
    /// 30.4 days, as in iTunes.
    Months,
}

impl TimeUnit {
    fn seconds(self) -> u64 {
        match self {
            TimeUnit::Days => 86_400,
            TimeUnit::Weeks => 604_800,
            TimeUnit::Months => 2_628_000,
        }
    }
}

/// One condition. Text comparisons are case-insensitive; dates are Unix seconds (UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    Text { field: TextField, op: TextOp, value: String },
    Number { field: NumField, op: NumOp, value: u64 },
    /// Between `from` and `to`, both inclusive (`negate`: outside the range).
    NumberRange { field: NumField, from: u64, to: u64, negate: bool },
    Date { field: DateField, op: NumOp, value: i64 },
    DateRange { field: DateField, from: i64, to: i64, negate: bool },
    /// In the last `amount` days/weeks/months (`negate`: not in the last…). A song without
    /// that date (never played…) is not "in the last".
    InTheLast { field: DateField, amount: u32, unit: TimeUnit, negate: bool },
    /// Is (or is not) part of a compilation.
    Compilation(bool),
    /// Is (or is not) music, audiobook or podcast (`kinds`: sum of the codes from
    /// [`crate::audio::MediaKind::code`]).
    MediaKind { kinds: u32, negate: bool },
    /// Is (or is not) in another playlist.
    Playlist { id: u64, negate: bool },
    /// A rule type this library does not interpret; it is kept as is and no song matches it.
    Other { field: u32, action: u32, data: Vec<u8> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Match {
    /// All rules must match.
    #[default]
    All,
    /// One is enough.
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitKind {
    Songs,
    Minutes,
    Hours,
    Megabytes,
    Gigabytes,
}

/// Which songs are kept when there is a limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitOrder {
    Random,
    Title,
    Album,
    Artist,
    Genre,
    MostRecentlyAdded,
    LeastRecentlyAdded,
    MostPlayed,
    LeastPlayed,
    MostRecentlyPlayed,
    LeastRecentlyPlayed,
    HighestRating,
    LowestRating,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub kind: LimitKind,
    pub value: u32,
    pub order: LimitOrder,
}

/// Definition of a smart playlist.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SmartRules {
    pub matching: Match,
    /// No rules: every song (useful with a limit).
    pub rules: Vec<Rule>,
    pub limit: Option<Limit>,
}

// ---------------------------------------------------------------- codes (libgpod, itdb.h)

const DATE_ID: u64 = 0x2dae_2dae_2dae_2dae;
const A_IS: u32 = 0x0000_0001;
const A_GT: u32 = 0x0000_0010;
const A_LT: u32 = 0x0000_0040;
const A_RANGE: u32 = 0x0000_0100;
const A_LAST: u32 = 0x0000_0200;
const A_AND: u32 = 0x0000_0400;
const A_STR: u32 = 0x0100_0000;
const A_NOT: u32 = 0x0200_0000;
const F_COMPILATION: u32 = 0x1F;
const F_PLAYLIST: u32 = 0x28;
const F_VIDEO_KIND: u32 = 0x3C;

impl TextField {
    fn code(self) -> u32 {
        match self {
            TextField::Title => 0x02,
            TextField::Album => 0x03,
            TextField::Artist => 0x04,
            TextField::Genre => 0x08,
            TextField::Kind => 0x09,
            TextField::Comment => 0x0E,
            TextField::Composer => 0x12,
            TextField::AlbumArtist => 0x47,
        }
    }
    fn from_code(c: u32) -> Option<Self> {
        use TextField::*;
        [Title, Album, Artist, Genre, Kind, Comment, Composer, AlbumArtist].into_iter().find(|f| f.code() == c)
    }
    fn mhod(self) -> u32 {
        match self {
            TextField::Title => 1,
            TextField::Album => 3,
            TextField::Artist => 4,
            TextField::Genre => 5,
            TextField::Kind => 6,
            TextField::Comment => 8,
            TextField::Composer => 12,
            TextField::AlbumArtist => 22,
        }
    }
}

impl NumField {
    fn code(self) -> u32 {
        match self {
            NumField::Bitrate => 0x05,
            NumField::SampleRate => 0x06,
            NumField::Year => 0x07,
            NumField::TrackNumber => 0x0B,
            NumField::Size => 0x0C,
            NumField::Duration => 0x0D,
            NumField::PlayCount => 0x16,
            NumField::DiscNumber => 0x18,
            NumField::Rating => 0x19,
            NumField::SkipCount => 0x44,
        }
    }
    fn from_code(c: u32) -> Option<Self> {
        use NumField::*;
        [Bitrate, SampleRate, Year, TrackNumber, Size, Duration, PlayCount, DiscNumber, Rating, SkipCount]
            .into_iter()
            .find(|f| f.code() == c)
    }
}

impl DateField {
    fn code(self) -> u32 {
        match self {
            DateField::Modified => 0x0A,
            DateField::Added => 0x10,
            DateField::LastPlayed => 0x17,
            DateField::LastSkipped => 0x45,
        }
    }
    fn from_code(c: u32) -> Option<Self> {
        use DateField::*;
        [Modified, Added, LastPlayed, LastSkipped].into_iter().find(|f| f.code() == c)
    }
}

impl TextOp {
    fn action(self) -> u32 {
        A_STR
            | match self {
                TextOp::Is => 0x01,
                TextOp::IsNot => A_NOT | 0x01,
                TextOp::Contains => 0x02,
                TextOp::DoesNotContain => A_NOT | 0x02,
                TextOp::StartsWith => 0x04,
                TextOp::DoesNotStartWith => A_NOT | 0x04,
                TextOp::EndsWith => 0x08,
                TextOp::DoesNotEndWith => A_NOT | 0x08,
            }
    }
    fn from_action(a: u32) -> Option<Self> {
        use TextOp::*;
        [Is, IsNot, Contains, DoesNotContain, StartsWith, DoesNotStartWith, EndsWith, DoesNotEndWith]
            .into_iter()
            .find(|o| o.action() == a)
    }
}

impl NumOp {
    fn action(self) -> u32 {
        match self {
            NumOp::Is => A_IS,
            NumOp::IsNot => A_NOT | A_IS,
            NumOp::GreaterThan => A_GT,
            NumOp::NotGreaterThan => A_NOT | A_GT,
            NumOp::LessThan => A_LT,
            NumOp::NotLessThan => A_NOT | A_LT,
        }
    }
    fn from_action(a: u32) -> Option<Self> {
        use NumOp::*;
        [Is, IsNot, GreaterThan, NotGreaterThan, LessThan, NotLessThan].into_iter().find(|o| o.action() == a)
    }
    fn test(self, v: i128, x: i128) -> bool {
        match self {
            NumOp::Is => v == x,
            NumOp::IsNot => v != x,
            NumOp::GreaterThan => v > x,
            NumOp::NotGreaterThan => v <= x,
            NumOp::LessThan => v < x,
            NumOp::NotLessThan => v >= x,
        }
    }
}

impl LimitKind {
    fn code(self) -> u8 {
        match self {
            LimitKind::Minutes => 1,
            LimitKind::Megabytes => 2,
            LimitKind::Songs => 3,
            LimitKind::Hours => 4,
            LimitKind::Gigabytes => 5,
        }
    }
    fn from_code(c: u8) -> Option<Self> {
        use LimitKind::*;
        [Minutes, Megabytes, Songs, Hours, Gigabytes].into_iter().find(|k| k.code() == c)
    }
}

impl LimitOrder {
    /// (order byte, reversed)
    fn code(self) -> (u8, bool) {
        match self {
            LimitOrder::Random => (0x02, false),
            LimitOrder::Title => (0x03, false),
            LimitOrder::Album => (0x04, false),
            LimitOrder::Artist => (0x05, false),
            LimitOrder::Genre => (0x07, false),
            LimitOrder::MostRecentlyAdded => (0x10, false),
            LimitOrder::LeastRecentlyAdded => (0x10, true),
            LimitOrder::MostPlayed => (0x14, false),
            LimitOrder::LeastPlayed => (0x14, true),
            LimitOrder::MostRecentlyPlayed => (0x15, false),
            LimitOrder::LeastRecentlyPlayed => (0x15, true),
            LimitOrder::HighestRating => (0x17, false),
            LimitOrder::LowestRating => (0x17, true),
        }
    }
    fn from_code(c: u8, rev: bool) -> Option<Self> {
        use LimitOrder::*;
        [
            Random,
            Title,
            Album,
            Artist,
            Genre,
            MostRecentlyAdded,
            LeastRecentlyAdded,
            MostPlayed,
            LeastPlayed,
            MostRecentlyPlayed,
            LeastRecentlyPlayed,
            HighestRating,
            LowestRating,
        ]
        .into_iter()
        .find(|o| o.code() == (c, rev) || (o.code().0 == c && c <= 0x07))
    }
}

// ---------------------------------------------------------------- encoding

fn be32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_be_bytes());
}
fn be64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_be_bytes());
}
fn rd32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?))
}
fn rd64(d: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_be_bytes(d.get(o..o + 8)?.try_into().ok()?))
}

/// Numeric values of a rule: from (value, date, units) and to (value, date, units).
type Nums = [u64; 6];

impl Rule {
    fn check(&self) -> Result<()> {
        match self {
            Rule::Text { value, .. } if value.is_empty() || value.encode_utf16().count() > 255 => {
                fmt_err("rule text must be 1 to 255 characters long")
            }
            Rule::InTheLast { amount: 0, .. } => fmt_err("\"in the last\" needs an amount greater than 0"),
            Rule::MediaKind { kinds: 0, .. } => fmt_err("give at least one media kind"),
            _ => Ok(()),
        }
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let (field, action, nums): (u32, u32, Option<Nums>) = match self {
            Rule::Text { field, op, value } => {
                be32(out, field.code());
                be32(out, op.action());
                out.extend_from_slice(&[0; 44]);
                let s: Vec<u8> = value.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
                be32(out, s.len() as u32);
                out.extend_from_slice(&s);
                return;
            }
            Rule::Other { field, action, data } => {
                be32(out, *field);
                be32(out, *action);
                out.extend_from_slice(data);
                return;
            }
            Rule::Number { field, op, value } => (field.code(), op.action(), Some([*value, 0, 1, *value, 0, 1])),
            Rule::NumberRange { field, from, to, negate } => {
                (field.code(), A_RANGE | if *negate { A_NOT } else { 0 }, Some([*from, 0, 1, *to, 0, 1]))
            }
            Rule::Date { field, op, value } => {
                let m = unix_to_mac(*value) as u64;
                (field.code(), op.action(), Some([m, 0, 1, m, 0, 1]))
            }
            Rule::DateRange { field, from, to, negate } => (
                field.code(),
                A_RANGE | if *negate { A_NOT } else { 0 },
                Some([unix_to_mac(*from) as u64, 0, 1, unix_to_mac(*to) as u64, 0, 1]),
            ),
            Rule::InTheLast { field, amount, unit, negate } => (
                field.code(),
                A_LAST | if *negate { A_NOT } else { 0 },
                Some([DATE_ID, (-(*amount as i64)) as u64, unit.seconds(), DATE_ID, 0, 1]),
            ),
            Rule::Compilation(yes) => (F_COMPILATION, if *yes { A_IS } else { A_NOT | A_IS }, Some([0; 6])),
            Rule::MediaKind { kinds, negate } => {
                let k = *kinds as u64;
                (F_VIDEO_KIND, A_AND | if *negate { A_NOT } else { 0 }, Some([k, 0, 1, k, 0, 1]))
            }
            Rule::Playlist { id, negate } => {
                (F_PLAYLIST, A_IS | if *negate { A_NOT } else { 0 }, Some([*id, 0, 1, *id, 0, 1]))
            }
        };
        be32(out, field);
        be32(out, action);
        out.extend_from_slice(&[0; 44]);
        be32(out, 0x44);
        for n in nums.unwrap() {
            be64(out, n);
        }
        out.extend_from_slice(&[0; 20]);
    }

    /// Reads one rule; returns the rule and the number of bytes it takes.
    fn decode(d: &[u8]) -> Option<(Rule, usize)> {
        let field = rd32(d, 0)?;
        let action = rd32(d, 4)?;
        let len = rd32(d, 52)? as usize;
        let total = 56 + len;
        let raw = d.get(8..total)?;
        let other = || Rule::Other { field, action, data: raw.to_vec() };
        if action & A_STR != 0 {
            let u: Vec<u16> = d[56..total].chunks_exact(2).map(|b| u16::from_be_bytes([b[0], b[1]])).collect();
            let r = match (TextField::from_code(field), TextOp::from_action(action)) {
                (Some(field), Some(op)) => Rule::Text { field, op, value: String::from_utf16_lossy(&u) },
                _ => other(),
            };
            return Some((r, total));
        }
        if len != 0x44 {
            return Some((other(), total));
        }
        let n: Vec<u64> = (0..6).map(|i| rd64(d, 56 + 8 * i)).collect::<Option<_>>()?;
        let negate = action & A_NOT != 0;
        let base = action & !A_NOT;
        let r = if let Some(field) = NumField::from_code(field) {
            match (base, NumOp::from_action(action)) {
                (A_RANGE, _) => Rule::NumberRange { field, from: n[0], to: n[3], negate },
                (_, Some(op)) => Rule::Number { field, op, value: n[0] },
                _ => other(),
            }
        } else if let Some(field) = DateField::from_code(field) {
            let unix = |m: u64| mac_to_unix(m as u32).unwrap_or(-crate::itunesdb::MAC_EPOCH_OFFSET);
            match (base, NumOp::from_action(action)) {
                (A_LAST, _) => {
                    let unit = match n[2] {
                        86_400 => Some(TimeUnit::Days),
                        604_800 => Some(TimeUnit::Weeks),
                        2_628_000 => Some(TimeUnit::Months),
                        _ => None,
                    };
                    match (unit, (n[1] as i64).checked_neg()) {
                        (Some(unit), Some(a)) if a > 0 && a <= u32::MAX as i64 => {
                            Rule::InTheLast { field, amount: a as u32, unit, negate }
                        }
                        _ => other(),
                    }
                }
                (A_RANGE, _) => Rule::DateRange { field, from: unix(n[0]), to: unix(n[3]), negate },
                (_, Some(op)) => Rule::Date { field, op, value: unix(n[0]) },
                _ => other(),
            }
        } else {
            match (field, base) {
                (F_COMPILATION, A_IS) => Rule::Compilation(!negate),
                (F_VIDEO_KIND, A_AND) if n[0] <= u32::MAX as u64 => Rule::MediaKind { kinds: n[0] as u32, negate },
                (F_PLAYLIST, A_IS) => Rule::Playlist { id: n[0], negate },
                _ => other(),
            }
        };
        Some((r, total))
    }
}

fn mhod_leaf(kind: u32, data: Vec<u8>) -> Chunk {
    let mut header = vec![0u8; 24];
    header[..4].copy_from_slice(b"mhod");
    header[4..8].copy_from_slice(&24u32.to_le_bytes());
    header[12..16].copy_from_slice(&kind.to_le_bytes());
    Chunk { tag: *b"mhod", header, body: Body::Leaf(data) }
}

impl SmartRules {
    fn check(&self) -> Result<()> {
        for r in &self.rules {
            r.check()?;
        }
        if let Some(l) = &self.limit {
            if l.value == 0 {
                return fmt_err("the limit must be greater than 0");
            }
        }
        Ok(())
    }

    /// mhod 50: settings (as in libgpod: 72 bytes of data).
    fn prefs_mhod(&self) -> Chunk {
        let mut d = vec![0u8; 72];
        d[0] = 1; // live updating
        d[1] = !self.rules.is_empty() as u8;
        let l = self.limit.unwrap_or(Limit { kind: LimitKind::Songs, value: 25, order: LimitOrder::Random });
        d[2] = self.limit.is_some() as u8;
        d[3] = l.kind.code();
        let (order, rev) = l.order.code();
        d[4] = order;
        d[8..12].copy_from_slice(&l.value.to_le_bytes());
        d[13] = rev as u8;
        mhod_leaf(50, d)
    }

    /// "SLst" block (mhod 51, and `container.smart_criteria` in iTunes).
    pub fn to_slst(&self) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(b"SLst");
        be32(&mut d, 0x0001_0001);
        be32(&mut d, self.rules.len() as u32);
        be32(&mut d, (self.matching == Match::Any) as u32);
        d.extend_from_slice(&[0; 120]);
        for r in &self.rules {
            r.encode(&mut d);
        }
        d
    }

    /// Reads the rules from a playlist's mhod 50 and 51.
    fn from_mhods(prefs: &[u8], slst: &[u8]) -> Result<Self> {
        let bad = || Error::Format("malformed smart playlist rules".into());
        if prefs.len() < 14 || slst.get(0..4) != Some(b"SLst") {
            return Err(bad());
        }
        let n = rd32(slst, 8).ok_or_else(bad)? as usize;
        let matching = if rd32(slst, 12).ok_or_else(bad)? == 1 { Match::Any } else { Match::All };
        let mut rules = Vec::with_capacity(n.min(256));
        let mut off = 136;
        for _ in 0..n {
            let (r, len) = Rule::decode(slst.get(off..).ok_or_else(bad)?).ok_or_else(bad)?;
            rules.push(r);
            off += len;
        }
        if prefs[1] == 0 {
            rules.clear(); // rules disabled
        }
        let limit = if prefs[2] != 0 {
            let value = u32::from_le_bytes(prefs[8..12].try_into().unwrap());
            match (LimitKind::from_code(prefs[3]), LimitOrder::from_code(prefs[4], prefs[13] != 0)) {
                (Some(kind), Some(order)) => Some(Limit { kind, value, order }),
                _ => return fmt_err("unknown smart playlist limit"),
            }
        } else {
            None
        };
        Ok(SmartRules { matching, rules, limit })
    }
}

// ---------------------------------------------------------------- evaluation

/// What we need to know about a song to evaluate the rules.
struct Song {
    dbid: u64,
    texts: HashMap<u32, String>,
    year: u32,
    track: u32,
    disc: u32,
    bitrate: u32,
    sample_rate: u32,
    size: u32,
    duration: u32,
    plays: u32,
    skips: u32,
    rating: u8,
    added: Option<i64>,
    modified: Option<i64>,
    played: Option<i64>,
    skipped: Option<i64>,
    compilation: bool,
    media: u32,
}

impl Song {
    fn text(&self, f: TextField) -> String {
        self.texts.get(&f.mhod()).map(|s| s.to_lowercase()).unwrap_or_default()
    }
    fn num(&self, f: NumField) -> u64 {
        match f {
            NumField::Year => self.year as u64,
            NumField::TrackNumber => self.track as u64,
            NumField::DiscNumber => self.disc as u64,
            NumField::Bitrate => self.bitrate as u64,
            NumField::SampleRate => self.sample_rate as u64,
            NumField::Size => self.size as u64,
            NumField::Duration => self.duration as u64,
            NumField::PlayCount => self.plays as u64,
            NumField::SkipCount => self.skips as u64,
            NumField::Rating => self.rating as u64,
        }
    }
    fn date(&self, f: DateField) -> Option<i64> {
        match f {
            DateField::Added => self.added,
            DateField::Modified => self.modified,
            DateField::LastPlayed => self.played,
            DateField::LastSkipped => self.skipped,
        }
    }

    fn matches(&self, r: &Rule, now: i64, lists: &HashMap<u64, HashSet<u64>>) -> bool {
        match r {
            Rule::Text { field, op, value } => {
                let (v, x) = (self.text(*field), value.to_lowercase());
                match op {
                    TextOp::Is => v == x,
                    TextOp::IsNot => v != x,
                    TextOp::Contains => v.contains(&x),
                    TextOp::DoesNotContain => !v.contains(&x),
                    TextOp::StartsWith => v.starts_with(&x),
                    TextOp::DoesNotStartWith => !v.starts_with(&x),
                    TextOp::EndsWith => v.ends_with(&x),
                    TextOp::DoesNotEndWith => !v.ends_with(&x),
                }
            }
            Rule::Number { field, op, value } => op.test(self.num(*field) as i128, *value as i128),
            Rule::NumberRange { field, from, to, negate } => {
                let v = self.num(*field);
                (v >= *from.min(to) && v <= *from.max(to)) != *negate
            }
            Rule::Date { field, op, value } => match self.date(*field) {
                Some(d) => op.test(d as i128, *value as i128),
                None => matches!(op, NumOp::IsNot | NumOp::NotGreaterThan | NumOp::LessThan),
            },
            Rule::DateRange { field, from, to, negate } => match self.date(*field) {
                Some(d) => (d >= *from.min(to) && d <= *from.max(to)) != *negate,
                None => *negate,
            },
            Rule::InTheLast { field, amount, unit, negate } => {
                let since = now - *amount as i64 * unit.seconds() as i64;
                self.date(*field).is_some_and(|d| d > since) != *negate
            }
            Rule::Compilation(yes) => self.compilation == *yes,
            Rule::MediaKind { kinds, negate } => (self.media & kinds != 0) != *negate,
            Rule::Playlist { id, negate } => lists.get(id).is_some_and(|s| s.contains(&self.dbid)) != *negate,
            Rule::Other { .. } => false,
        }
    }
}

/// Songs (dbid) that match `rules`, in library order (or in the limit's order).
fn evaluate(rules: &SmartRules, songs: &[Song], lists: &HashMap<u64, HashSet<u64>>, now: i64) -> Vec<u64> {
    let mut hit: Vec<&Song> = songs
        .iter()
        .filter(|s| {
            rules.rules.is_empty()
                || match rules.matching {
                    Match::All => rules.rules.iter().all(|r| s.matches(r, now, lists)),
                    Match::Any => rules.rules.iter().any(|r| s.matches(r, now, lists)),
                }
        })
        .collect();
    let Some(limit) = rules.limit else { return hit.iter().map(|s| s.dbid).collect() };
    let key = |s: &Song, f: TextField| sort_key(&s.text(f));
    match limit.order {
        LimitOrder::Random => {
            let mut keyed: Vec<(u64, &Song)> = hit.into_iter().map(|s| (random_u64(), s)).collect();
            keyed.sort_by_key(|k| k.0);
            hit = keyed.into_iter().map(|k| k.1).collect();
        }
        LimitOrder::Title => hit.sort_by_key(|s| key(s, TextField::Title)),
        LimitOrder::Album => hit.sort_by_key(|s| key(s, TextField::Album)),
        LimitOrder::Artist => hit.sort_by_key(|s| key(s, TextField::Artist)),
        LimitOrder::Genre => hit.sort_by_key(|s| key(s, TextField::Genre)),
        LimitOrder::MostRecentlyAdded => hit.sort_by_key(|s| std::cmp::Reverse(s.added)),
        LimitOrder::LeastRecentlyAdded => hit.sort_by_key(|s| s.added),
        LimitOrder::MostPlayed => hit.sort_by_key(|s| std::cmp::Reverse(s.plays)),
        LimitOrder::LeastPlayed => hit.sort_by_key(|s| s.plays),
        LimitOrder::MostRecentlyPlayed => hit.sort_by_key(|s| std::cmp::Reverse(s.played)),
        LimitOrder::LeastRecentlyPlayed => hit.sort_by_key(|s| s.played),
        LimitOrder::HighestRating => hit.sort_by_key(|s| std::cmp::Reverse(s.rating)),
        LimitOrder::LowestRating => hit.sort_by_key(|s| s.rating),
    }
    // What each song counts for and the allowed total, in fine-grained units.
    let (cap, cost): (u64, fn(&Song) -> u64) = match limit.kind {
        LimitKind::Songs => (limit.value as u64, |_| 1),
        LimitKind::Minutes => (limit.value as u64 * 60_000, |s| s.duration as u64),
        LimitKind::Hours => (limit.value as u64 * 3_600_000, |s| s.duration as u64),
        LimitKind::Megabytes => ((limit.value as u64) << 20, |s| s.size as u64),
        LimitKind::Gigabytes => ((limit.value as u64) << 30, |s| s.size as u64),
    };
    let mut total = 0u64;
    let mut out = Vec::new();
    for s in hit {
        if total >= cap {
            break;
        }
        let c = cost(s);
        if total + c <= cap {
            total += c;
            out.push(s.dbid);
        }
    }
    out
}

/// Rules of a playlist (mhyp), if it is a smart one.
fn rules_of(p: &Chunk) -> Option<Result<SmartRules>> {
    let leaf = |t: u32| {
        p.children().iter().find(|c| &c.tag == b"mhod" && mhod_type(c) == t).and_then(|c| match &c.body {
            Body::Leaf(d) => Some(d.clone()),
            _ => None,
        })
    };
    if !is_smart(p) {
        return None;
    }
    Some(match (leaf(50), leaf(51)) {
        (Some(a), Some(b)) => SmartRules::from_mhods(&a, &b),
        _ => fmt_err("smart playlist without settings or rules"),
    })
}

impl Ipod {
    fn songs(&self, db: &mut crate::writer::DbFile) -> Result<Vec<Song>> {
        let stats = self.stats()?;
        let tracks = dataset_list(db, 1).ok_or_else(|| Error::Format("no track list".into()))?;
        Ok(tracks
            .iter()
            .map(|t| {
                let dbid = hu64(t, 0x70);
                let st = stats.get(&dbid).copied().unwrap_or_default();
                let texts = [1, 3, 4, 5, 6, 8, 12, 22].into_iter().filter_map(|k| child_text(t, k).map(|s| (k, s))).collect();
                Song {
                    dbid,
                    texts,
                    year: hu32(t, 0x34),
                    track: hu32(t, 0x2C),
                    disc: hu32(t, 0x5C),
                    bitrate: hu32(t, 0x38),
                    sample_rate: hu32(t, 0x3C) >> 16,
                    size: hu32(t, 0x24),
                    duration: hu32(t, 0x28),
                    plays: if stats.contains_key(&dbid) { st.play_count } else { hu32(t, 0x50) },
                    skips: if stats.contains_key(&dbid) { st.skip_count } else { hu32(t, 0x98) },
                    rating: if stats.contains_key(&dbid) { st.rating } else { t.header[0x1F] },
                    added: mac_to_unix(hu32(t, 0x68)),
                    modified: mac_to_unix(hu32(t, 0x20)),
                    played: if stats.contains_key(&dbid) { st.last_played } else { mac_to_unix(hu32(t, 0x58)) },
                    skipped: st.last_skipped,
                    compilation: t.header[0x1E] != 0,
                    media: hu32(t, 0xD0),
                }
            })
            .collect())
    }

    /// Songs (dbid) of every playlist, for "in playlist" rules.
    fn list_members(&self) -> Result<HashMap<u64, HashSet<u64>>> {
        Ok(self.playlists()?.into_iter().map(|p| (p.id, p.tracks.into_iter().collect())).collect())
    }

    /// Songs a playlist with these rules would have (writes nothing).
    pub fn preview_smart(&self, rules: &SmartRules) -> Result<Vec<u64>> {
        rules.check()?;
        let mut db = self.read_db()?;
        let songs = self.songs(&mut db)?;
        Ok(evaluate(rules, &songs, &self.list_members()?, crate::add::now_unix()))
    }

    /// Creates a smart playlist and returns its id.
    pub fn create_smart_playlist(&self, name: &str, rules: &SmartRules, rnd: &[u8; 23]) -> Result<u64> {
        let members = self.preview_smart(rules)?;
        let mhods = vec![rules.prefs_mhod(), mhod_leaf(51, rules.to_slst())];
        self.create_list(name, mhods, &members, rnd)
    }

    /// Rules of a smart playlist.
    pub fn smart_rules(&self, id: u64) -> Result<SmartRules> {
        let mut db = self.read_db()?;
        let lists = any_lists(&mut db, id)?;
        rules_of(lists[0]).unwrap_or_else(|| fmt_err("not a smart playlist"))
    }

    /// Changes the rules of a smart playlist and recomputes its songs.
    pub fn set_smart_rules(&self, id: u64, rules: &SmartRules, rnd: &[u8; 23]) -> Result<usize> {
        rules.check()?;
        let mut db = self.read_db()?;
        for p in any_lists(&mut db, id)? {
            if !is_smart(p) {
                return fmt_err("not a smart playlist");
            }
            for c in p.children_mut().unwrap().iter_mut().filter(|c| &c.tag == b"mhod") {
                match mhod_type(c) {
                    50 => *c = rules.prefs_mhod(),
                    51 => *c = mhod_leaf(51, rules.to_slst()),
                    _ => {}
                }
            }
        }
        self.refresh_in(&mut db, Some(id), rnd).map(|r| r.first().map_or(0, |r| r.1))
    }

    /// Recomputes the songs of every user-created smart playlist. Returns (id, song count)
    /// for each one.
    pub fn refresh_smart_playlists(&self, rnd: &[u8; 23]) -> Result<Vec<(u64, usize)>> {
        let mut db = self.read_db()?;
        self.refresh_in(&mut db, None, rnd)
    }

    fn refresh_in(&self, db: &mut crate::writer::DbFile, only: Option<u64>, rnd: &[u8; 23]) -> Result<Vec<(u64, usize)>> {
        let (mac, cf) = now_dates();
        let now = crate::add::now_unix();
        let songs = self.songs(db)?;
        let mut members = self.list_members()?;
        // Playlists to recompute, with their rules (once per id).
        let mut todo: Vec<(u64, SmartRules)> = Vec::new();
        for kind in PLAYLIST_SETS {
            let Some(lists) = dataset_list(db, kind) else { continue };
            for p in lists.iter().filter(|p| &p.tag == b"mhyp" && p.header.get(0x14) == Some(&0)) {
                let id = hu64(p, 0x1C);
                if only.is_some_and(|o| o != id) || todo.iter().any(|t| t.0 == id) {
                    continue;
                }
                if let Some(r) = rules_of(p) {
                    todo.push((id, r?));
                }
            }
        }
        if todo.is_empty() {
            if only.is_some() {
                return fmt_err("not a smart playlist");
            }
            return Ok(Vec::new());
        }
        let mut maker = MhipMaker::new(db, mac)?;
        let mut result = Vec::new();
        for (id, rules) in &todo {
            let new = evaluate(rules, &songs, &members, now);
            let mut mhips = Vec::with_capacity(new.len());
            for &d in &new {
                mhips.push(maker.make(d)?);
            }
            for p in any_lists(db, *id)? {
                let ch = p.children_mut().unwrap();
                ch.retain(|c| &c.tag != b"mhip");
                ch.extend(mhips.iter().cloned());
                set_u32(p, 0x58, mac);
            }
            self.with_library(|tx| {
                tx.execute("DELETE FROM item_to_container WHERE container_pid = ?", [*id as i64])?;
                for (pos, &d) in new.iter().enumerate() {
                    tx.execute(
                        "INSERT INTO item_to_container (item_pid, container_pid, physical_order) VALUES (?, ?, ?)",
                        params![d as i64, *id as i64, pos as i64],
                    )?;
                }
                renumber_items(tx, *id as i64)?;
                tx.execute("UPDATE container SET date_modified = ? WHERE pid = ?", params![cf, *id as i64])?;
                Ok(())
            })?;
            result.push((*id, new.len()));
            members.insert(*id, new.into_iter().collect());
        }
        self.write_db(db, rnd)?;
        Ok(result)
    }
}
