//! Playlists on a copy of the real database (testdata/, not in git).

use ipodkit::writer::DbFile;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const RND: &[u8; 23] = &hashab::LIBGPOD_RND;

struct Fixture {
    copy: Ipod,
    dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture(name: &str) -> Option<Fixture> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !src.exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-pl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let copy = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    Some(Fixture { copy, dir })
}

fn lib(ipod: &Ipod) -> Connection {
    Connection::open(ipod.itlp_dir().join("Library.itdb")).unwrap()
}

/// Songs of a playlist in SQLite, by physical_order (which must be 0, 1, 2…).
fn sql_items(ipod: &Ipod, id: u64) -> Vec<u64> {
    let c = lib(ipod);
    let rows: Vec<(i64, i64)> = c
        .prepare("SELECT item_pid, physical_order FROM item_to_container WHERE container_pid = ? ORDER BY physical_order")
        .unwrap()
        .query_map([id as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for (i, (_, o)) in rows.iter().enumerate() {
        assert_eq!(*o, i as i64, "physical_order is not consecutive");
    }
    rows.into_iter().map(|r| r.0 as u64).collect()
}

fn name_orders(ipod: &Ipod) -> Vec<(String, i64)> {
    let c = lib(ipod);
    let mut s = c.prepare("SELECT name, name_order FROM container ORDER BY name_order").unwrap();
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

fn check(ipod: &Ipod) {
    let db = ipod.database().unwrap();
    assert_eq!(db.tracks.len(), 180, "the songs must not change");
    // mhip ids are unique across the whole database (they share a counter with mhit/mhia/mhii).
    let raw = DbFile::parse(&std::fs::read(ipod.itunesdb_path().unwrap()).unwrap()).unwrap();
    let mut ids = HashSet::new();
    for sd in &raw.datasets {
        for l in sd.children() {
            for it in l.children() {
                if &it.tag == b"mhyp" {
                    for ip in it.children().iter().filter(|c| &c.tag == b"mhip") {
                        assert!(ids.insert(ip.header_u32(0x14).unwrap()), "duplicate mhip id");
                    }
                } else if matches!(&it.tag, b"mhit" | b"mhia" | b"mhii") {
                    assert!(ids.insert(it.header_u32(0x10).unwrap()), "duplicate id");
                }
            }
        }
    }
    // Every regular playlist in iTunesCDB has its container with the same songs.
    for p in ipod.playlists().unwrap().iter().filter(|p| !p.is_master && !p.is_smart) {
        let name: String = lib(ipod).query_row("SELECT name FROM container WHERE pid = ?", [p.id as i64], |r| r.get(0)).unwrap();
        assert_eq!(name, p.name);
        assert_eq!(sql_items(ipod, p.id), p.tracks, "playlist '{}'", p.name);
    }
    // Every container has its container_ui row in Dynamic.itdb (without it the iPod does not show the playlist).
    let pids = |c: &Connection, sql: &str| -> Vec<i64> {
        c.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    let dynamic = Connection::open(ipod.itlp_dir().join("Dynamic.itdb")).unwrap();
    assert_eq!(
        pids(&lib(ipod), "SELECT pid FROM container ORDER BY pid"),
        pids(&dynamic, "SELECT container_pid FROM container_ui ORDER BY container_pid"),
        "container and container_ui do not match"
    );
    let ok: String = lib(ipod).query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(ok, "ok");
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok, "{v:?}");
}

#[test]
fn create_add_remove_rename_and_delete() {
    let Some(f) = fixture("cycle") else { return };
    let ipod = &f.copy;
    let tracks: Vec<u64> = ipod.database().unwrap().tracks.iter().map(|t| t.dbid).collect();

    let id = ipod.create_playlist("  My list  ", RND).unwrap();
    let p = ipod.find_playlist("my LIST").unwrap();
    assert_eq!((p.id, p.name.as_str(), p.tracks.len(), p.is_master, p.is_smart), (id, "My list", 0, false, false));
    assert_eq!(ipod.find_playlist(&format!("{id:#x}")).unwrap().id, id);
    check(ipod);
    assert_eq!(
        name_orders(ipod).iter().map(|(n, o)| (n.as_str(), *o)).collect::<Vec<_>>(),
        vec![("iPod de Tinaut1986", 100), ("Audiolibros", 200), ("My list", 300), ("Música", 400)]
    );

    // Adding keeps the given order and skips duplicates.
    let pick = [tracks[50], tracks[3], tracks[120], tracks[3]];
    assert_eq!(ipod.add_to_playlist(id, &pick, RND).unwrap(), 3);
    assert_eq!(ipod.find_playlist("My list").unwrap().tracks, vec![tracks[50], tracks[3], tracks[120]]);
    assert_eq!(ipod.add_to_playlist(id, &[tracks[3]], RND).unwrap(), 0);
    assert_eq!(ipod.add_to_playlist(id, &[tracks[7]], RND).unwrap(), 1);
    check(ipod);

    // Removing one from the middle: the rest keep their order.
    assert_eq!(ipod.remove_from_playlist(id, &[tracks[3]], RND).unwrap(), 1);
    assert_eq!(ipod.find_playlist("My list").unwrap().tracks, vec![tracks[50], tracks[120], tracks[7]]);
    check(ipod);

    // Renaming reorders name_order.
    ipod.rename_playlist(id, "Zzz final", RND).unwrap();
    assert!(ipod.find_playlist("My list").is_err());
    assert_eq!(ipod.find_playlist("zzz final").unwrap().tracks.len(), 3);
    assert_eq!(name_orders(ipod).last().unwrap(), &("Zzz final".to_string(), 400));
    check(ipod);

    // Deleting: it disappears from both places and the songs remain.
    ipod.delete_playlist(id, RND).unwrap();
    assert!(ipod.find_playlist("Zzz final").is_err());
    let n: i64 = lib(ipod).query_row("SELECT COUNT(*) FROM item_to_container WHERE container_pid = ?", [id as i64], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
    check(ipod);
}

#[test]
fn create_and_delete_leaves_database_unchanged() {
    let Some(f) = fixture("roundtrip") else { return };
    let ipod = &f.copy;
    let body = |i: &Ipod| DbFile::parse(&std::fs::read(i.itunesdb_path().unwrap()).unwrap()).unwrap().body_bytes();
    let before = body(ipod);
    let orders = name_orders(ipod);
    let id = ipod.create_playlist("Temporary", RND).unwrap();
    let t = ipod.database().unwrap().tracks[0].dbid;
    ipod.add_to_playlist(id, &[t], RND).unwrap();
    ipod.delete_playlist(id, RND).unwrap();
    assert!(body(ipod) == before, "iTunesCDB has changed");
    assert_eq!(name_orders(ipod), orders);
    check(ipod);
}

#[test]
fn master_and_smart_are_untouchable() {
    let Some(f) = fixture("protected") else { return };
    let ipod = &f.copy;
    let t = ipod.database().unwrap().tracks[0].dbid;
    for p in ipod.playlists().unwrap().iter().filter(|p| p.is_master || p.is_smart) {
        assert!(ipod.rename_playlist(p.id, "x", RND).is_err(), "{}", p.name);
        assert!(ipod.delete_playlist(p.id, RND).is_err(), "{}", p.name);
        assert!(ipod.add_to_playlist(p.id, &[t], RND).is_err(), "{}", p.name);
        assert!(ipod.remove_from_playlist(p.id, &[t], RND).is_err(), "{}", p.name);
    }
    assert!(ipod.create_playlist("   ", RND).is_err());
    check(ipod);
}

#[test]
fn deleting_song_removes_it_from_playlists() {
    let Some(f) = fixture("delete") else { return };
    let ipod = &f.copy;
    let tracks: Vec<u64> = ipod.database().unwrap().tracks.iter().map(|t| t.dbid).collect();
    let id = ipod.create_playlist("With deleted", RND).unwrap();
    ipod.add_to_playlist(id, &[tracks[0], tracks[1], tracks[2]], RND).unwrap();
    ipod.remove_track(tracks[1], RND).unwrap();
    let p = ipod.find_playlist("With deleted").unwrap();
    assert_eq!(p.tracks, vec![tracks[0], tracks[2]]);
    // physical_order may have a gap after deleting the song; the others stay in order.
    let c = lib(ipod);
    let rows: Vec<i64> = c
        .prepare("SELECT item_pid FROM item_to_container WHERE container_pid = ? ORDER BY physical_order")
        .unwrap()
        .query_map([id as i64], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows, vec![tracks[0] as i64, tracks[2] as i64]);
}
