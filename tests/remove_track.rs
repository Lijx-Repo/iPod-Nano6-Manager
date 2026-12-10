//! Removing tracks from a copy of the real database (testdata/, not in git).

use ipodkit::artwork::ArtworkDb;
use ipodkit::audio::TrackInfo;
use ipodkit::writer::DbFile;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const ITHMB: [&str; 4] = ["F1073_1.ithmb", "F1074_1.ithmb", "F1085_1.ithmb", "F1089_1.ithmb"];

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
    if !src.join("iPod_Control/Artwork/ArtworkDB").exists() || !mp3.exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-rm-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let copy = Ipod::open(src).unwrap().rewrite_copy(&dir, &hashab::LIBGPOD_RND).unwrap();
    Some(Fixture { copy, mp3, dir })
}

fn count(ipod: &Ipod, db: &str, table: &str) -> i64 {
    let c = Connection::open(ipod.itlp_dir().join(db)).unwrap();
    c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

/// (dbid, artwork id) of every track, read from the mhit.
fn track_art(ipod: &Ipod) -> Vec<(u64, u32)> {
    let raw = DbFile::parse(&std::fs::read(ipod.itunesdb_path().unwrap()).unwrap()).unwrap();
    let ds = raw.datasets.iter().find(|d| d.header_u32(12) == Some(1)).unwrap();
    ds.children()[0]
        .children()
        .iter()
        .map(|t| (u64::from_le_bytes(t.header[0x70..0x78].try_into().unwrap()), t.header_u32(0x160).unwrap()))
        .collect()
}

fn artdb(ipod: &Ipod) -> ArtworkDb {
    ArtworkDb::parse(&std::fs::read(ipod.artwork_dir().join("ArtworkDB")).unwrap()).unwrap()
}

/// Pixels of every image in every format: {(id, format) -> pixels}.
fn all_pixels(ipod: &Ipod) -> HashMap<(u32, u32), Vec<u8>> {
    let db = artdb(ipod);
    let mut out = HashMap::new();
    for m in db.images() {
        let id = m.header_u32(0x10).unwrap();
        for f in db.formats().unwrap() {
            out.insert((id, f.id), db.read_image(&ipod.artwork_dir(), id, f.id).unwrap().2);
        }
    }
    out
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
    let ids: Vec<u32> = db.tracks.iter().map(|t| t.id).collect();
    for p in db.playlists.iter().chain(&db.podcast_playlists) {
        assert!(p.track_ids.iter().all(|i| ids.contains(i)), "playlist {:?} points to a removed track", p.name);
    }
    // Every track with artwork points to an image that exists.
    let images: Vec<u32> = artdb(ipod).images().iter().map(|m| m.header_u32(0x10).unwrap()).collect();
    for (dbid, art) in track_art(ipod) {
        assert!(art == 0 || images.contains(&art), "track {dbid:#x} points to image {art}, which does not exist");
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
fn removes_track_from_shared_album() {
    let Some(f) = fixture("shared") else { return };
    let before = f.copy.database().unwrap();
    let arts = track_art(&f.copy);
    // A track whose album and artwork are shared with other tracks.
    let t = before
        .tracks
        .iter()
        .find(|t| {
            let art = arts.iter().find(|a| a.0 == t.dbid).unwrap().1;
            art != 0
                && arts.iter().filter(|a| a.1 == art).count() > 1
                && before.tracks.iter().filter(|o| o.album() == t.album()).count() > 1
        })
        .unwrap()
        .clone();
    let audio = f.copy.control_dir().join("Music").join(t.ipod_path().unwrap()[":iPod_Control:Music:".len()..].replace(':', "/"));
    // The copy has no MP3s: put a placeholder in its place.
    std::fs::create_dir_all(audio.parent().unwrap()).unwrap();
    std::fs::write(&audio, b"audio").unwrap();
    let pixels = all_pixels(&f.copy);
    let sizes: Vec<u64> = ITHMB.iter().map(|n| std::fs::metadata(f.copy.artwork_dir().join(n)).unwrap().len()).collect();

    let r = f.copy.remove_track(t.dbid, &hashab::LIBGPOD_RND).unwrap();
    assert_eq!(r.id, t.id);
    assert!(!r.album_removed && r.artwork_removed.is_none());
    assert!(!audio.exists(), "the audio is still there");

    check_consistent(&f.copy, before.tracks.len() - 1);
    let after = f.copy.database().unwrap();
    assert_eq!(after.albums.len(), before.albums.len());
    assert!(after.tracks.iter().all(|x| x.dbid != t.dbid));
    // The artwork does not change.
    assert_eq!(all_pixels(&f.copy), pixels);
    let now: Vec<u64> = ITHMB.iter().map(|n| std::fs::metadata(f.copy.artwork_dir().join(n)).unwrap().len()).collect();
    assert_eq!(now, sizes);
}

#[test]
fn add_then_remove_leaves_everything_as_it_was() {
    let Some(f) = fixture("roundtrip") else { return };
    let lib_path = f.copy.itlp_dir().join("Library.itdb");
    let tables = ["album", "artist", "genre_map", "composer", "track_artist"];
    let counts: Vec<i64> = tables.iter().map(|t| count(&f.copy, "Library.itdb", t)).collect();
    let db0 = f.copy.database().unwrap();
    let ithmb: Vec<Vec<u8>> = ITHMB.iter().map(|n| std::fs::read(f.copy.artwork_dir().join(n)).unwrap()).collect();
    let genre_orders = |p: &Path| -> Vec<(i64, i64)> {
        let c = Connection::open(p).unwrap();
        let mut s = c.prepare("SELECT pid, genre_order FROM item ORDER BY pid").unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    };
    let go0 = genre_orders(&lib_path);

    // Track with a new album, artist, genre, composer and artwork (PNG: matches none).
    let mut info = TrackInfo::from_file(&f.mp3).unwrap();
    info.title = "Test song".into();
    info.artist = Some("Test Artist".into());
    info.album_artist = None;
    info.album = Some("Test Album".into());
    info.genre = Some("Aaa Test Genre".into()); // first in order: shifts all the others
    info.composer = Some("Test Composer".into());
    let mut png = Vec::new();
    image::load_from_memory(info.artwork.as_deref().unwrap())
        .unwrap()
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    info.artwork = Some(png);
    let added = f.copy.add_track(&f.mp3, &info, &hashab::LIBGPOD_RND).unwrap();
    assert_eq!(added.artwork, Some((164, false)));

    let r = f.copy.remove_track(added.pid as u64, &hashab::LIBGPOD_RND).unwrap();
    assert!(r.album_removed && r.artist_removed);
    assert_eq!(r.artwork_removed, Some(164));
    assert!(!f.copy.control_dir().join("Music").join(&added.location).exists());

    check_consistent(&f.copy, db0.tracks.len());
    let now: Vec<i64> = tables.iter().map(|t| count(&f.copy, "Library.itdb", t)).collect();
    assert_eq!(now, counts, "{tables:?}");
    let db1 = f.copy.database().unwrap();
    assert_eq!((db1.albums.len(), db1.artists.len()), (db0.albums.len(), db0.artists.len()));
    assert_eq!(genre_orders(&lib_path), go0, "genre_order did not return to its value");
    for (n, b) in ITHMB.iter().zip(&ithmb) {
        assert!(&std::fs::read(f.copy.artwork_dir().join(n)).unwrap() == b, "{n} did not return to its state");
    }
    assert_eq!(artdb(&f.copy).images().len(), 51);
}

#[test]
fn shared_artwork_changes_owner() {
    let Some(f) = fixture("owner") else { return };
    let arts = track_art(&f.copy);
    let db = artdb(&f.copy);
    // A shared image whose reference track exists.
    let (img, owner) = db
        .images()
        .iter()
        .map(|m| m.header_u32(0x10).unwrap())
        .filter(|id| arts.iter().filter(|a| a.1 == *id).count() > 1)
        .find_map(|id| db.image_owner(id).filter(|o| arts.iter().any(|a| a.0 == *o)).map(|o| (id, o)))
        .unwrap();

    let r = f.copy.remove_track(owner, &hashab::LIBGPOD_RND).unwrap();
    assert!(r.artwork_removed.is_none());
    let new_owner = artdb(&f.copy).image_owner(img).unwrap();
    assert_ne!(new_owner, owner);
    assert!(track_art(&f.copy).iter().any(|a| a.0 == new_owner && a.1 == img));
    check_consistent(&f.copy, arts.len() - 1);
}

#[test]
fn removing_an_image_compacts_the_ithmb_files() {
    let Some(f) = fixture("compact") else { return };
    let used: Vec<u32> = track_art(&f.copy).iter().map(|a| a.1).collect();
    let mut db = artdb(&f.copy);
    // An image no track uses (iTunes leaves a few behind) that is not the last one.
    let ids: Vec<u32> = db.images().iter().map(|m| m.header_u32(0x10).unwrap()).collect();
    let victim = *ids[..ids.len() - 1].iter().find(|id| !used.contains(id)).unwrap();
    let before = all_pixels(&f.copy);
    let sizes: Vec<u64> = ITHMB.iter().map(|n| std::fs::metadata(f.copy.artwork_dir().join(n)).unwrap().len()).collect();

    db.remove_image(&f.copy.artwork_dir(), victim).unwrap();
    std::fs::write(f.copy.artwork_dir().join("ArtworkDB"), db.to_bytes()).unwrap();

    let after = all_pixels(&f.copy);
    assert_eq!(after.len(), before.len() - 4);
    for (k, px) in &after {
        assert!(before[k] == *px, "image {k:?} changed during compaction");
    }
    for ((n, s), img) in ITHMB.iter().zip(&sizes).zip([115200u64, 5000, 15488, 6728]) {
        assert_eq!(std::fs::metadata(f.copy.artwork_dir().join(n)).unwrap().len(), s - img, "{n}");
    }
    assert!(!f.copy.artwork_dir().join("F1073_1.ithmb.tmp").exists());
}
