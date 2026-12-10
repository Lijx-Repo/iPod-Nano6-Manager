//! Smart playlists on a copy of the real database (testdata/).

use ipodkit::smart::*;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const RND: &[u8; 23] = &hashab::LIBGPOD_RND;

struct Fixture {
    ipod: Ipod,
    dir: PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture(name: &str) -> Option<Fixture> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !src.join("iPod_Control/Artwork/ArtworkDB").exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-smart-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ipod = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    Some(Fixture { ipod, dir })
}

fn library(ipod: &Ipod) -> Connection {
    Connection::open(ipod.itlp_dir().join("Library.itdb")).unwrap()
}

/// Songs of the playlist in Library.itdb, in order.
fn sql_members(ipod: &Ipod, id: u64) -> Vec<u64> {
    library(ipod)
        .prepare("SELECT item_pid FROM item_to_container WHERE container_pid = ? ORDER BY physical_order")
        .unwrap()
        .query_map([id as i64], |r| r.get::<_, i64>(0))
        .unwrap()
        .map(|r| r.unwrap() as u64)
        .collect()
}

fn signed(ipod: &Ipod) {
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok, "{v:?}");
}

#[test]
fn same_format_as_itunes() {
    // The iPod's "Música" playlist: media kind & 0x1021b1 and not & 0x208004.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g/iPod_Control/iTunes/iTunes Library.itlp/Library.itdb");
    if !src.exists() {
        return;
    }
    let c = Connection::open_with_flags(&src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let blob: Vec<u8> = c.query_row("SELECT smart_criteria FROM container WHERE distinguished_kind = 4", [], |r| r.get(0)).unwrap();
    let rules = SmartRules {
        matching: Match::All,
        rules: vec![Rule::MediaKind { kinds: 0x1021b1, negate: false }, Rule::MediaKind { kinds: 0x208004, negate: true }],
        limit: None,
    };
    assert_eq!(rules.to_slst(), blob);
}

#[test]
fn create_read_and_evaluate() {
    let Some(f) = fixture("create") else { return };
    let ipod = &f.ipod;
    let db = ipod.database().unwrap();
    let stats = ipod.stats().unwrap();

    // Every possible rule reads back as written.
    let all_kinds = SmartRules {
        matching: Match::Any,
        rules: vec![
            Rule::Text { field: TextField::Artist, op: TextOp::Contains, value: "Uematsu".into() },
            Rule::Text { field: TextField::Genre, op: TextOp::IsNot, value: "Pop".into() },
            Rule::Number { field: NumField::Year, op: NumOp::GreaterThan, value: 2000 },
            Rule::NumberRange { field: NumField::Rating, from: 60, to: 100, negate: false },
            Rule::Date { field: DateField::Added, op: NumOp::LessThan, value: 1_500_000_000 },
            Rule::DateRange { field: DateField::LastPlayed, from: 1_400_000_000, to: 1_500_000_000, negate: true },
            Rule::InTheLast { field: DateField::LastPlayed, amount: 3, unit: TimeUnit::Weeks, negate: false },
            Rule::Compilation(true),
            Rule::MediaKind { kinds: 8, negate: true },
        ],
        limit: Some(Limit { kind: LimitKind::Hours, value: 2, order: LimitOrder::LeastRecentlyAdded }),
    };
    let id = ipod.create_smart_playlist("All kinds of rules", &all_kinds, RND).unwrap();
    assert_eq!(ipod.smart_rules(id).unwrap(), all_kinds);
    signed(ipod);

    // Artist contains "a" and rating >= 4 stars.
    let rules = SmartRules {
        matching: Match::All,
        rules: vec![
            Rule::Text { field: TextField::Artist, op: TextOp::Contains, value: "A".into() },
            Rule::Number { field: NumField::Rating, op: NumOp::NotLessThan, value: 80 },
        ],
        limit: None,
    };
    let expected: Vec<u64> = db
        .tracks
        .iter()
        .filter(|t| t.artist().is_some_and(|a| a.to_lowercase().contains('a')) && stats[&t.dbid].rating >= 80)
        .map(|t| t.dbid)
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(ipod.preview_smart(&rules).unwrap(), expected);
    let id = ipod.create_smart_playlist("Good with A", &rules, RND).unwrap();
    let p = ipod.find_playlist("Good with A").unwrap();
    assert!(p.is_smart && p.id == id);
    assert_eq!(p.tracks, expected);
    assert_eq!(sql_members(ipod, id), expected);
    let ui: i64 = Connection::open(ipod.itlp_dir().join("Dynamic.itdb"))
        .unwrap()
        .query_row("SELECT COUNT(*) FROM container_ui WHERE container_pid = ?", [id as i64], |r| r.get(0))
        .unwrap();
    assert_eq!(ui, 1);
    signed(ipod);

    // Its songs cannot be edited by hand; it can be renamed and deleted.
    assert!(ipod.add_to_playlist(id, &[db.tracks[0].dbid], RND).is_err());
    ipod.rename_playlist(id, "Favorites with A", RND).unwrap();
    assert_eq!(ipod.find_playlist("Favorites with A").unwrap().tracks, expected);
    ipod.delete_playlist(id, RND).unwrap();
    assert!(ipod.find_playlist("Favorites with A").is_err());
    assert!(sql_members(ipod, id).is_empty());
    signed(ipod);
}

#[test]
fn limits_and_dates() {
    let Some(f) = fixture("limits") else { return };
    let ipod = &f.ipod;
    let db = ipod.database().unwrap();
    let stats = ipod.stats().unwrap();

    // The 5 most played.
    let top = SmartRules {
        limit: Some(Limit { kind: LimitKind::Songs, value: 5, order: LimitOrder::MostPlayed }),
        ..Default::default()
    };
    let got = ipod.preview_smart(&top).unwrap();
    assert_eq!(got.len(), 5);
    let mut plays: Vec<u32> = stats.values().map(|s| s.play_count).collect();
    plays.sort_unstable_by(|a, b| b.cmp(a));
    let mut got_plays: Vec<u32> = got.iter().map(|d| stats[d].play_count).collect();
    got_plays.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(got_plays, plays[..5]);

    // 30 random minutes: never over, and no song that would fit is left out.
    let half_hour = SmartRules {
        limit: Some(Limit { kind: LimitKind::Minutes, value: 30, order: LimitOrder::Random }),
        ..Default::default()
    };
    let got = ipod.preview_smart(&half_hour).unwrap();
    let len = |d: &u64| db.tracks.iter().find(|t| t.dbid == *d).unwrap().length_ms as u64;
    let total: u64 = got.iter().map(len).sum();
    assert!(total <= 30 * 60_000 && total > 20 * 60_000, "{total}");
    assert_eq!(got.iter().collect::<HashSet<_>>().len(), got.len());

    // Dates: played in the last month, and never played.
    let recent = SmartRules {
        rules: vec![Rule::InTheLast { field: DateField::LastPlayed, amount: 1, unit: TimeUnit::Months, negate: false }],
        ..Default::default()
    };
    let never = SmartRules { rules: vec![Rule::Number { field: NumField::PlayCount, op: NumOp::Is, value: 0 }], ..Default::default() };
    let month_ago = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 - 2_628_000;
    let n_recent = stats.values().filter(|s| s.last_played.is_some_and(|d| d > month_ago)).count();
    assert_eq!(ipod.preview_smart(&recent).unwrap().len(), n_recent);
    let n_never = stats.values().filter(|s| s.play_count == 0).count();
    assert_eq!(ipod.preview_smart(&never).unwrap().len(), n_never);
    let not_recent = SmartRules {
        rules: vec![Rule::InTheLast { field: DateField::LastPlayed, amount: 1, unit: TimeUnit::Months, negate: true }],
        ..Default::default()
    };
    assert_eq!(ipod.preview_smart(&not_recent).unwrap().len(), db.tracks.len() - n_recent);

    // Invalid rules.
    let bad = SmartRules { rules: vec![Rule::Text { field: TextField::Title, op: TextOp::Is, value: String::new() }], ..Default::default() };
    assert!(ipod.preview_smart(&bad).is_err());
}

#[test]
fn updates_on_refresh() {
    let Some(f) = fixture("refresh") else { return };
    let ipod = &f.ipod;
    let five = SmartRules { rules: vec![Rule::Number { field: NumField::Rating, op: NumOp::Is, value: 100 }], ..Default::default() };
    let id = ipod.create_smart_playlist("Five stars", &five, RND).unwrap();
    let before = ipod.find_playlist("Five stars").unwrap().tracks;
    // In another smart playlist: "in-playlist Five stars".
    let nested = SmartRules { rules: vec![Rule::Playlist { id, negate: false }], ..Default::default() };
    let nested_id = ipod.create_smart_playlist("Copy", &nested, RND).unwrap();
    assert_eq!(ipod.find_playlist("Copy").unwrap().tracks, before);

    let t = ipod.database().unwrap().tracks.into_iter().find(|t| !before.contains(&t.dbid)).unwrap();
    ipod.set_rating(t.dbid, 100, RND).unwrap();
    assert_eq!(ipod.find_playlist("Five stars").unwrap().tracks, before, "does not change by itself");
    let r = ipod.refresh_smart_playlists(RND).unwrap();
    assert_eq!(r, vec![(id, before.len() + 1), (nested_id, before.len() + 1)]);
    let after = ipod.find_playlist("Five stars").unwrap().tracks;
    assert!(after.contains(&t.dbid));
    assert_eq!(sql_members(ipod, id), after);
    assert_eq!(ipod.find_playlist("Copy").unwrap().tracks, after);

    // Changing the rules recomputes that playlist.
    let four = SmartRules { rules: vec![Rule::Number { field: NumField::Rating, op: NumOp::Is, value: 80 }], ..Default::default() };
    let n = ipod.set_smart_rules(id, &four, RND).unwrap();
    assert_eq!(ipod.smart_rules(id).unwrap(), four);
    assert_eq!(ipod.find_playlist("Five stars").unwrap().tracks.len(), n);
    assert!(ipod.set_smart_rules(ipod.create_playlist("Regular", RND).unwrap(), &four, RND).is_err());
    signed(ipod);
}

#[test]
fn rules_as_text() {
    let lists = |q: &str| -> ipodkit::Result<u64> {
        match q {
            "Favorites" => Ok(42),
            _ => Err(ipodkit::Error::NotFound(q.into())),
        }
    };
    let names = |id: u64| if id == 42 { "Favorites".to_string() } else { id.to_string() };
    for (text, rule) in [
        ("artist contains Nobuo Uematsu", Rule::Text { field: TextField::Artist, op: TextOp::Contains, value: "Nobuo Uematsu".into() }),
        ("Genre IS-NOT \"Pop\"", Rule::Text { field: TextField::Genre, op: TextOp::IsNot, value: "Pop".into() }),
        ("stars >= 4", Rule::Number { field: NumField::Rating, op: NumOp::NotLessThan, value: 80 }),
        ("rating = 50", Rule::Number { field: NumField::Rating, op: NumOp::Is, value: 50 }),
        ("Year between 1990 AND 1999", Rule::NumberRange { field: NumField::Year, from: 1990, to: 1999, negate: false }),
        ("duration > 300", Rule::Number { field: NumField::Duration, op: NumOp::GreaterThan, value: 300_000 }),
        ("size < 10", Rule::Number { field: NumField::Size, op: NumOp::LessThan, value: 10 << 20 }),
        ("added in-the-last 30 days", Rule::InTheLast { field: DateField::Added, amount: 30, unit: TimeUnit::Days, negate: false }),
        ("last-played not-in-the-last 2 months", Rule::InTheLast { field: DateField::LastPlayed, amount: 2, unit: TimeUnit::Months, negate: true }),
        ("not-compilation", Rule::Compilation(false)),
        ("kind is audiobook,podcast", Rule::MediaKind { kinds: 12, negate: false }),
        ("in-playlist Favorites", Rule::Playlist { id: 42, negate: false }),
    ] {
        let r = Rule::parse(text, &lists).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(r, rule, "{text}");
        // What is shown reads back the same.
        let shown = r.describe(&names);
        assert_eq!(Rule::parse(&shown, &lists).unwrap(), rule, "{shown}");
    }
    // Dates are read and shown in local time.
    let r = Rule::parse("added before 2015-07-30", &lists).unwrap();
    assert_eq!(r.describe(&names), "added before 2015-07-30");
    let r = Rule::parse("last-played between 2015-01-01 and 2015-12-31", &lists).unwrap();
    assert_eq!(r.describe(&names), "last-played between 2015-01-01 and 2015-12-31");
    for wrong in ["", "artist", "artist looks-like X", "stars >= many", "year between 1990 1999", "color is red", "in-playlist Other", "added before 2015-13-01"] {
        assert!(Rule::parse(wrong, &lists).is_err(), "{wrong}");
    }
    let l = Limit::parse("25 Songs Most-Played").unwrap();
    assert_eq!(l, Limit { kind: LimitKind::Songs, value: 25, order: LimitOrder::MostPlayed });
    assert_eq!(Limit::parse(&l.describe()).unwrap(), l);
    assert_eq!(Limit::parse("2 hours").unwrap().order, LimitOrder::Random);
    assert!(Limit::parse("2 liters").is_err());
}

#[test]
fn from_c() {
    use ipodkit::ffi::*;
    use std::ffi::{CStr, CString};
    use std::ptr;
    let Some(f) = fixture("c") else { return };
    unsafe {
        let mut h = ptr::null_mut();
        let root = CString::new(f.dir.to_str().unwrap()).unwrap();
        assert_eq!(ipodkit_open(root.as_ptr(), &mut h), IPODKIT_OK);
        let texts = [CString::new("stars >= 4").unwrap(), CString::new("year > 2000").unwrap()];
        let rules: Vec<*const std::ffi::c_char> = texts.iter().map(|c| c.as_ptr()).collect();
        let name = CString::new("Good and new").unwrap();
        let limit = CString::new("10 songs highest-rated").unwrap();
        let mut id = 0u64;
        assert_eq!(ipodkit_smart_create(h, name.as_ptr(), rules.as_ptr(), 2, false, limit.as_ptr(), &mut id), IPODKIT_OK);
        let mut s = ptr::null_mut();
        assert_eq!(ipodkit_smart_describe(h, id, &mut s), IPODKIT_OK);
        let text = CStr::from_ptr(s).to_str().unwrap().to_owned();
        ipodkit_string_free(s);
        assert_eq!(text, "match all:\n  stars >= 4\n  year > 2000\nlimit: 10 songs highest-rated\n");
        let bad = CString::new("stars looks-like 4").unwrap();
        let bad_rules = [bad.as_ptr()];
        let mut n = 0usize;
        assert_eq!(ipodkit_smart_set_rules(h, id, bad_rules.as_ptr(), 1, false, ptr::null(), &mut n), IPODKIT_ERR_FORMAT);
        assert_eq!(ipodkit_smart_set_rules(h, id, ptr::null(), 0, false, limit.as_ptr(), &mut n), IPODKIT_OK);
        assert_eq!(n, 10);
        let mut lists = 0usize;
        assert_eq!(ipodkit_smart_refresh(h, &mut lists), IPODKIT_OK);
        assert_eq!(lists, 1);
        ipodkit_close(h);
    }
    signed(&f.ipod);
}
