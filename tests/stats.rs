//! Valoraciones, reproducciones y fechas sobre una copia de la base real (testdata/).

use ipodkit::audio::TrackInfo;
use ipodkit::ffi::*;
use ipodkit::itunesdb::mac_to_unix;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::ptr;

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
    let dir = std::env::temp_dir().join(format!("ipodkit-stats-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ipod = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    Some(Fixture { ipod, dir })
}

fn dynamic(ipod: &Ipod) -> Connection {
    Connection::open(ipod.itlp_dir().join("Dynamic.itdb")).unwrap()
}

fn signed(ipod: &Ipod) {
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok, "{v:?}");
}

#[test]
fn lee_lo_que_lleva_el_ipod_y_fechas_en_utc() {
    let Some(f) = fixture("leer") else { return };
    let ipod = &f.ipod;
    let stats = ipod.stats().unwrap();
    let db = ipod.database().unwrap();
    assert_eq!(stats.len(), db.tracks.len());
    let c = dynamic(ipod);
    let (mut fechas, mut con_valoracion) = (0, 0);
    for t in &db.tracks {
        let s = stats[&t.dbid];
        assert_eq!(s, ipod.track_stats(t.dbid).unwrap());
        let (plays, rating, date): (i64, i64, i64) = c
            .query_row("SELECT play_count_user, user_rating, date_played FROM item_stats WHERE item_pid = ?", [t.dbid as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap();
        assert_eq!((s.play_count as i64, s.rating as i64), (plays, rating));
        // iTunesCDB (hora local) y Dynamic.itdb (UTC) dan la misma última reproducción.
        if let (Some(cdb), Some(sql)) = (mac_to_unix(t.last_played), s.last_played) {
            assert_eq!(cdb, sql, "{:?}", t.title());
            assert_eq!(sql, date + 978_307_200);
            fechas += 1;
        }
        con_valoracion += (s.rating > 0) as usize;
    }
    assert!(fechas > 50 && con_valoracion > 30, "{fechas} {con_valoracion}");
}

#[test]
fn valorar_fijar_reproducciones_y_recoger_las_nuevas() {
    let Some(f) = fixture("escribir") else { return };
    let ipod = &f.ipod;
    let t = ipod.database().unwrap().tracks.into_iter().find(|t| t.play_count > 0).unwrap();

    // Valoración.
    assert!(ipod.set_rating(t.dbid, 50, RND).is_err());
    assert!(ipod.set_rating(t.dbid, 120, RND).is_err());
    assert!(matches!(ipod.set_rating(1, 80, RND), Err(ipodkit::Error::NotFound(_))));
    ipod.set_rating(t.dbid, 80, RND).unwrap();
    assert_eq!(ipod.track_stats(t.dbid).unwrap().rating, 80);
    let cdb = ipod.database().unwrap().tracks.into_iter().find(|x| x.dbid == t.dbid).unwrap();
    assert_eq!(cdb.rating, 80);
    signed(ipod);

    // Reproducciones fijadas: pasan a ser la referencia.
    ipod.set_play_counts(t.dbid, 5, 2, RND).unwrap();
    let s = ipod.track_stats(t.dbid).unwrap();
    assert_eq!((s.play_count, s.skip_count, s.new_plays, s.new_skips, s.rating), (5, 2, 0, 0, 80));
    let cdb = ipod.database().unwrap().tracks.into_iter().find(|x| x.dbid == t.dbid).unwrap();
    assert_eq!(cdb.play_count, 5);
    signed(ipod);

    // El iPod reproduce 3 veces y salta 1: aparecen como nuevas hasta recogerlas.
    dynamic(ipod)
        .execute(
            "UPDATE item_stats SET play_count_user = play_count_user + 3, skip_count_user = skip_count_user + 1 WHERE item_pid = ?",
            [t.dbid as i64],
        )
        .unwrap();
    let s = ipod.track_stats(t.dbid).unwrap();
    assert_eq!((s.play_count, s.new_plays, s.new_skips), (8, 3, 1));
    assert!(ipod.mark_stats_synced().unwrap() >= 1);
    assert!(ipod.stats().unwrap().values().all(|s| s.new_plays == 0 && s.new_skips == 0));
    assert_eq!(ipod.track_stats(t.dbid).unwrap().play_count, 8);
    assert_eq!(ipod.mark_stats_synced().unwrap(), 0);

    // Reiniciar: sin fecha de última reproducción.
    ipod.set_play_counts(t.dbid, 0, 0, RND).unwrap();
    let s = ipod.track_stats(t.dbid).unwrap();
    assert_eq!((s.play_count, s.skip_count, s.last_played, s.last_skipped), (0, 0, None, None));
    let played: i64 = dynamic(ipod)
        .query_row("SELECT has_been_played FROM item_stats WHERE item_pid = ?", [t.dbid as i64], |r| r.get(0))
        .unwrap();
    assert_eq!(played, 0);
    signed(ipod);
}

#[test]
fn las_canciones_nuevas_llevan_la_hora_bien() {
    let Some(f) = fixture("alta") else { return };
    let mp3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/audio/sleep_away.mp3");
    if !mp3.exists() {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let a = f.ipod.add_track(&mp3, &TrackInfo::from_file(&mp3).unwrap(), RND).unwrap();
    let t = f.ipod.database().unwrap().tracks.into_iter().find(|t| t.dbid == a.pid as u64).unwrap();
    let added = mac_to_unix(t.time_added).unwrap();
    assert!((added - now).abs() < 60, "alta {added}, ahora {now}");
    let s = f.ipod.track_stats(t.dbid).unwrap();
    assert_eq!((s.play_count, s.rating, s.last_played), (0, 0, None));
}

#[test]
fn desde_c() {
    let Some(f) = fixture("c") else { return };
    let stats = f.ipod.stats().unwrap();
    unsafe {
        let mut h = ptr::null_mut();
        let root = CString::new(f.dir.to_str().unwrap()).unwrap();
        assert_eq!(ipodkit_open(root.as_ptr(), &mut h), IPODKIT_OK);
        let mut l = ptr::null_mut();
        assert_eq!(ipodkit_list_tracks(h, &mut l), IPODKIT_OK);
        let mut dbid = 0;
        for i in 0..ipodkit_tracks_count(l) {
            let mut t = std::mem::zeroed::<IpodkitTrack>();
            assert_eq!(ipodkit_tracks_get(l, i, &mut t), IPODKIT_OK);
            let s = stats[&t.dbid];
            assert_eq!((t.play_count, t.skip_count, t.rating, t.new_plays), (s.play_count, s.skip_count, s.rating as u32, s.new_plays));
            assert_eq!(t.last_played, s.last_played.unwrap_or(0));
            dbid = t.dbid;
        }
        ipodkit_tracks_free(l);
        assert_eq!(ipodkit_set_rating(h, dbid, 300), IPODKIT_ERR_ARGUMENT);
        assert_eq!(ipodkit_set_rating(h, dbid, 30), IPODKIT_ERR_FORMAT);
        assert_eq!(ipodkit_set_rating(h, dbid, 100), IPODKIT_OK);
        assert_eq!(ipodkit_set_play_counts(h, dbid, 7, 1), IPODKIT_OK);
        let mut n = 99usize;
        assert_eq!(ipodkit_mark_stats_synced(h, &mut n), IPODKIT_OK);
        ipodkit_close(h);
    }
    signed(&f.ipod);
}
