//! Alta de canciones sobre una copia de la base real (testdata/, no incluida en git).

use ipodkit::audio::TrackInfo;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

struct Fixture {
    copy: Ipod,
    mp3: PathBuf,
    dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture(name: &str) -> Option<Fixture> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata");
    let (src, mp3) = (base.join("nano6g"), base.join("audio/sleep_away.mp3"));
    if !src.exists() || !mp3.exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let copy = Ipod::open(src).unwrap().rewrite_copy(&dir, &hashab::LIBGPOD_RND).unwrap();
    Some(Fixture { copy, mp3, dir })
}

fn count(ipod: &Ipod, db: &str, table: &str) -> i64 {
    let c = Connection::open(ipod.itlp_dir().join(db)).unwrap();
    c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

fn check_consistent(ipod: &Ipod, expected: usize) {
    let db = ipod.database().unwrap();
    assert_eq!(db.tracks.len(), expected);
    for (d, t) in [
        ("Library.itdb", "item"),
        ("Library.itdb", "avformat_info"),
        ("Library.itdb", "item_to_container"),
        ("Locations.itdb", "location"),
        ("Dynamic.itdb", "item_stats"),
    ] {
        assert_eq!(count(ipod, d, t) as usize, expected, "{d}/{t}");
    }
    let master = db.podcast_playlists.iter().chain(&db.playlists).find(|p| p.is_master).unwrap();
    assert_eq!(master.track_ids.len(), expected);

    // Cada mhit tiene su fila en item (dbid == pid) y su archivo de audio.
    let lib = Connection::open(ipod.itlp_dir().join("Library.itdb")).unwrap();
    for t in &db.tracks {
        let title: String = lib.query_row("SELECT title FROM item WHERE pid = ?", [t.dbid as i64], |r| r.get(0)).unwrap();
        assert_eq!(Some(title.as_str()), t.title());
    }
    for d in ["Library.itdb", "Locations.itdb", "Dynamic.itdb"] {
        let c = Connection::open(ipod.itlp_dir().join(d)).unwrap();
        let ok: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
        assert_eq!(ok, "ok", "{d}");
    }
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok, "{v:?}");
}

#[test]
fn anade_mp3_existente() {
    let Some(f) = fixture("add1") else { return };
    let before = f.copy.database().unwrap().tracks.len();
    let info = TrackInfo::from_file(&f.mp3).unwrap();
    let added = f.copy.add_track(&f.mp3, &info, &hashab::LIBGPOD_RND).unwrap();

    check_consistent(&f.copy, before + 1);
    let file = f.copy.control_dir().join("Music").join(&added.location);
    assert_eq!(std::fs::metadata(file).unwrap().len(), std::fs::metadata(&f.mp3).unwrap().len());

    // Álbum y artista ya existían: no se duplican.
    let db = f.copy.database().unwrap();
    assert_eq!(db.albums.len(), 42);
    assert_eq!(db.artists.len(), 30);
    let t = db.tracks.last().unwrap();
    assert_eq!(t.title(), Some("Sleep Away"));
    assert_eq!(t.ipod_path(), Some(format!(":iPod_Control:Music:{}", added.location.replace('/', ":")).as_str()));
}

#[test]
fn anade_con_album_artista_genero_y_compositor_nuevos() {
    let Some(f) = fixture("add2") else { return };
    let before = f.copy.database().unwrap().tracks.len();
    let lib_path = f.copy.itlp_dir().join("Library.itdb");
    let orders_before: Vec<(i64, i64, i64)> = {
        let c = Connection::open(&lib_path).unwrap();
        let mut s = c.prepare("SELECT pid, album_order, title_order FROM item ORDER BY pid").unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
    };

    let mut info = TrackInfo::from_file(&f.mp3).unwrap();
    info.title = "Canción de prueba".into();
    info.artist = Some("Artista de Prueba".into());
    info.album_artist = None;
    info.album = Some("Álbum de Prueba".into());
    info.genre = Some("Género de Prueba".into());
    info.composer = Some("Compositor de Prueba".into());
    f.copy.add_track(&f.mp3, &info, &hashab::LIBGPOD_RND).unwrap();

    check_consistent(&f.copy, before + 1);
    let db = f.copy.database().unwrap();
    assert_eq!(db.albums.len(), 43);
    assert_eq!(db.artists.len(), 31);
    assert_eq!(count(&f.copy, "Library.itdb", "album"), 44);
    assert_eq!(count(&f.copy, "Library.itdb", "artist"), 31);
    assert_eq!(count(&f.copy, "Library.itdb", "genre_map"), 17);
    assert_eq!(count(&f.copy, "Library.itdb", "composer"), 21);
    assert_eq!(count(&f.copy, "Library.itdb", "track_artist"), 36);

    // El orden relativo de las canciones existentes no cambia.
    let c = Connection::open(&lib_path).unwrap();
    let after: std::collections::HashMap<i64, (i64, i64)> = c
        .prepare("SELECT pid, album_order, title_order FROM item")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for (a, b) in orders_before.iter().zip(orders_before.iter().skip(1)) {
        let (x, y) = (after[&a.0], after[&b.0]);
        assert_eq!(a.1.cmp(&b.1), x.0.cmp(&y.0), "orden de álbum alterado");
        assert_eq!(a.2.cmp(&b.2), x.1.cmp(&y.1), "orden de título alterado");
    }
}
