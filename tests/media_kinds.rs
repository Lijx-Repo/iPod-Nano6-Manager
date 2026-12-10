//! Apple Lossless, audiolibros y podcasts sobre una copia de la base real (testdata/).

use ipodkit::audio::{AudioKind, MediaKind, TrackInfo};
use ipodkit::edit::TrackEdit;
use ipodkit::ffi::*;
use ipodkit::writer::DbFile;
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
    let dir = std::env::temp_dir().join(format!("ipodkit-media-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ipod = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    Some(Fixture { ipod, dir })
}

fn audio(name: &str) -> Option<PathBuf> {
    Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/audio").join(name)).filter(|p| p.exists())
}

/// Cabecera del mhit de la canción `dbid`.
fn mhit(ipod: &Ipod, dbid: u64) -> Vec<u8> {
    let raw = DbFile::parse(&std::fs::read(ipod.itunesdb_path().unwrap()).unwrap()).unwrap();
    let ds = raw.datasets.iter().find(|d| d.header_u32(12) == Some(1)).unwrap();
    ds.children()[0]
        .children()
        .iter()
        .find(|t| u64::from_le_bytes(t.header[0x70..0x78].try_into().unwrap()) == dbid)
        .unwrap()
        .header
        .clone()
}

fn library(ipod: &Ipod) -> Connection {
    Connection::open(ipod.itlp_dir().join("Library.itdb")).unwrap()
}

/// (media_kind, is_song, is_audio_book, is_podcast, remember_bookmark, exclude_from_shuffle, con podcast_info)
fn sql_kind(ipod: &Ipod, pid: i64) -> (i64, i64, i64, i64, i64, i64, bool) {
    let c = library(ipod);
    let r = c
        .query_row(
            "SELECT media_kind, is_song, is_audio_book, is_podcast, remember_bookmark, exclude_from_shuffle FROM item WHERE pid = ?",
            [pid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .unwrap();
    let pod: i64 = c.query_row("SELECT COUNT(*) FROM podcast_info WHERE item_pid = ?", [pid], |r| r.get(0)).unwrap();
    (r.0, r.1, r.2, r.3, r.4, r.5, pod == 1)
}

fn healthy(ipod: &Ipod) {
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok, "{v:?}");
    // La copia no lleva los audios originales ni está limpia de imágenes sin usar.
    use ipodkit::check::Problem;
    let p: Vec<_> = ipod
        .check()
        .unwrap()
        .into_iter()
        .filter(|p| !matches!(p, Problem::MissingAudio { .. } | Problem::UnusedArtwork { .. }))
        .collect();
    assert!(p.is_empty(), "{p:?}");
}

#[test]
fn apple_lossless() {
    let (Some(f), Some(alac)) = (fixture("alac"), audio("sleep_away_alac.m4a")) else { return };
    let info = TrackInfo::from_file(&alac).unwrap();
    assert_eq!((info.kind, info.media_kind), (AudioKind::Alac, MediaKind::Music));
    assert!(info.duration_ms > 190_000 && info.bitrate_kbps > 320, "{info:?}");
    let b = f.ipod.batch().unwrap();
    let a1 = b.add_track(&alac, &info, RND).unwrap();
    let a2 = b.add_track(&alac, &TrackInfo { title: "Otra".into(), ..info.clone() }, RND).unwrap();
    b.commit().unwrap();
    for a in [&a1, &a2] {
        let t = f.ipod.database().unwrap().tracks.into_iter().find(|t| t.dbid == a.pid as u64).unwrap();
        assert_eq!(t.strings[&ipodkit::itunesdb::mhod::FILETYPE].as_str(), "Archivo de audio Apple Lossless");
        let h = mhit(&f.ipod, t.dbid);
        assert_eq!(&h[0x18..0x1C], b" A4M");
        assert!(a.location.ends_with(".m4a"));
        let fmt: i64 = library(&f.ipod)
            .query_row("SELECT audio_format FROM avformat_info WHERE item_pid = ?", [a.pid], |r| r.get(0))
            .unwrap();
        assert_eq!(fmt, 502);
    }
    // Un AAC posterior no toma por plantilla la canción ALAC.
    if let Some(aac) = audio("sleep_away.m4a") {
        let a = f.ipod.add_track(&aac, &TrackInfo::from_file(&aac).unwrap(), RND).unwrap();
        let t = f.ipod.database().unwrap().tracks.into_iter().find(|t| t.dbid == a.pid as u64).unwrap();
        assert!(!t.strings.get(&ipodkit::itunesdb::mhod::FILETYPE).map_or("", |s| s.as_str()).contains("Lossless"));
    }
    healthy(&f.ipod);
}

#[test]
fn audiolibro_desde_m4b_y_podcast() {
    let (Some(f), Some(aac)) = (fixture("libro"), audio("sleep_away.m4a")) else { return };
    let m4b = f.dir.join("libro.m4b");
    std::fs::copy(&aac, &m4b).unwrap();
    let info = TrackInfo::from_file(&m4b).unwrap();
    assert_eq!((info.kind, info.media_kind), (AudioKind::M4a, MediaKind::Audiobook));
    let book = f.ipod.add_track(&m4b, &info, RND).unwrap();
    let pod_info = TrackInfo { title: "Episodio 1".into(), media_kind: MediaKind::Podcast, ..TrackInfo::from_file(&aac).unwrap() };
    let pod = f.ipod.add_track(&aac, &pod_info, RND).unwrap();

    let tracks = f.ipod.database().unwrap().tracks;
    let kind = |pid: i64| tracks.iter().find(|t| t.dbid == pid as u64).unwrap().media_kind();
    assert_eq!(kind(book.pid), Some(MediaKind::Audiobook));
    assert_eq!(kind(pod.pid), Some(MediaKind::Podcast));
    assert!(tracks.iter().filter(|t| t.dbid != book.pid as u64 && t.dbid != pod.pid as u64).all(|t| t.media_kind() == Some(MediaKind::Music)));

    let h = mhit(&f.ipod, book.pid as u64);
    assert_eq!((h[0xD0], h[0xA5], h[0xA6], h[0xA7]), (8, 1, 1, 0));
    assert_eq!(sql_kind(&f.ipod, book.pid), (8, 0, 1, 0, 1, 1, false));
    let h = mhit(&f.ipod, pod.pid as u64);
    assert_eq!((h[0xD0], h[0xA5], h[0xA6], h[0xA7], h[0xB2]), (4, 1, 1, 1, 2));
    assert_eq!(sql_kind(&f.ipod, pod.pid), (4, 0, 0, 1, 1, 1, true));
    let kinds: i64 = library(&f.ipod)
        .query_row("SELECT media_kinds FROM container WHERE pid = (SELECT primary_container_pid FROM db_info)", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kinds, 1 | 4 | 8);
    healthy(&f.ipod);

    // Volver a música: se quitan las marcas y la fila de podcast.
    let e = TrackEdit { media_kind: Some(MediaKind::Music), ..Default::default() };
    let r = f.ipod.edit_track(pod.pid as u64, &e, RND).unwrap();
    assert_eq!((r.before.media_kind, r.after.media_kind), (MediaKind::Podcast, MediaKind::Music));
    let h = mhit(&f.ipod, pod.pid as u64);
    assert_eq!((h[0xD0], h[0xA5], h[0xA6], h[0xA7]), (1, 0, 0, 0));
    assert_eq!(sql_kind(&f.ipod, pod.pid), (1, 1, 0, 0, 0, 0, false));
    // Y una canción que ya estaba, a audiolibro.
    let song = tracks.iter().find(|t| t.media_kind() == Some(MediaKind::Music)).unwrap().dbid;
    f.ipod.edit_track(song, &TrackEdit { media_kind: Some(MediaKind::Audiobook), ..Default::default() }, RND).unwrap();
    assert_eq!(sql_kind(&f.ipod, song as i64), (8, 0, 1, 0, 1, 1, false));
    assert_eq!(f.ipod.track_tags(song).unwrap().media_kind, MediaKind::Audiobook);
    healthy(&f.ipod);
}

/// (album_pid de la canción, item_count de su álbum)
fn album_of(ipod: &Ipod, pid: i64) -> (i64, i64) {
    library(ipod)
        .query_row("SELECT i.album_pid, a.item_count FROM item i JOIN album a ON a.pid = i.album_pid WHERE i.pid = ?", [pid], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap()
}

/// Un podcast con el mismo álbum y artista que una canción no entra en el álbum de la
/// música (el iPod contaría todas sus pistas como episodios), y al revés.
#[test]
fn podcast_en_album_propio() {
    let (Some(f), Some(aac)) = (fixture("podalbum"), audio("sleep_away.m4a")) else { return };
    let info = TrackInfo::from_file(&aac).unwrap();
    let pod = |t: &str| TrackInfo { title: t.into(), media_kind: MediaKind::Podcast, ..info.clone() };
    let b = f.ipod.batch().unwrap();
    let song = b.add_track(&aac, &info, RND).unwrap();
    let ep1 = b.add_track(&aac, &pod("Episodio 1"), RND).unwrap();
    let ep2 = b.add_track(&aac, &pod("Episodio 2"), RND).unwrap();
    b.commit().unwrap();

    let (music_album, _) = album_of(&f.ipod, song.pid);
    let (pod_album, n) = album_of(&f.ipod, ep1.pid);
    assert_ne!(music_album, pod_album);
    assert_eq!(album_of(&f.ipod, ep2.pid), (pod_album, 2));
    let tracks = f.ipod.database().unwrap().tracks;
    let album_id = |pid: i64| u32::from_le_bytes(mhit(&f.ipod, pid as u64)[0x120..0x124].try_into().unwrap());
    assert_ne!(album_id(song.pid), album_id(ep1.pid));
    assert_eq!(album_id(ep1.pid), album_id(ep2.pid));
    assert!(tracks.iter().filter(|t| album_id(t.dbid as i64) == album_id(ep1.pid)).all(|t| t.media_kind() == Some(MediaKind::Podcast)));
    assert_eq!(n, 2);
    healthy(&f.ipod);

    // Un episodio pasa a música: se va al álbum de la música.
    let (_, music_n) = album_of(&f.ipod, song.pid);
    f.ipod.edit_track(ep2.pid as u64, &TrackEdit { media_kind: Some(MediaKind::Music), ..Default::default() }, RND).unwrap();
    assert_eq!(album_of(&f.ipod, ep2.pid), (music_album, music_n + 1));
    assert_eq!(album_of(&f.ipod, ep1.pid), (pod_album, 1));
    healthy(&f.ipod);
    // El último episodio pasa a música: su álbum desaparece.
    f.ipod.edit_track(ep1.pid as u64, &TrackEdit { media_kind: Some(MediaKind::Music), ..Default::default() }, RND).unwrap();
    assert_eq!(album_of(&f.ipod, ep1.pid), (music_album, music_n + 2));
    let left: i64 = library(&f.ipod).query_row("SELECT COUNT(*) FROM album WHERE pid = ?", [pod_album], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
    healthy(&f.ipod);
    // Y una canción sola en su álbum que pasa a podcast se queda en él.
    let solo = f.ipod.add_track(&aac, &TrackInfo { album: Some("Álbum solitario".into()), ..info.clone() }, RND).unwrap();
    let (solo_album, _) = album_of(&f.ipod, solo.pid);
    f.ipod.edit_track(solo.pid as u64, &TrackEdit { media_kind: Some(MediaKind::Podcast), ..Default::default() }, RND).unwrap();
    assert_eq!(album_of(&f.ipod, solo.pid), (solo_album, 1));
    healthy(&f.ipod);
}

#[test]
fn desde_c() {
    let (Some(f), Some(aac)) = (fixture("c"), audio("sleep_away.m4a")) else { return };
    unsafe {
        let mut h = ptr::null_mut();
        let root = CString::new(f.dir.to_str().unwrap()).unwrap();
        assert_eq!(ipodkit_open(root.as_ptr(), &mut h), IPODKIT_OK);
        let path = CString::new(aac.to_str().unwrap()).unwrap();
        let mut added = std::mem::zeroed::<IpodkitAdded>();
        assert_eq!(ipodkit_add_track_as(h, path.as_ptr(), ptr::null(), ptr::null(), 3, &mut added), IPODKIT_ERR_ARGUMENT);
        assert_eq!(ipodkit_add_track_as(h, path.as_ptr(), ptr::null(), ptr::null(), IPODKIT_MEDIA_PODCAST, &mut added), IPODKIT_OK);
        let mut l = ptr::null_mut();
        assert_eq!(ipodkit_list_tracks(h, &mut l), IPODKIT_OK);
        let mut found = 0;
        for i in 0..ipodkit_tracks_count(l) {
            let mut t = std::mem::zeroed::<IpodkitTrack>();
            assert_eq!(ipodkit_tracks_get(l, i, &mut t), IPODKIT_OK);
            if t.dbid == added.dbid {
                assert_eq!(t.media_kind, IPODKIT_MEDIA_PODCAST as u32);
                found += 1;
            } else {
                assert_eq!(t.media_kind, IPODKIT_MEDIA_MUSIC as u32);
            }
        }
        ipodkit_tracks_free(l);
        assert_eq!(found, 1);
        let mut e = std::mem::zeroed::<IpodkitTrackEdit>();
        ipodkit_track_edit_init(&mut e);
        assert_eq!(e.media_kind, IPODKIT_KEEP);
        e.media_kind = 0;
        assert_eq!(ipodkit_edit_track(h, added.dbid, &e), IPODKIT_ERR_ARGUMENT);
        e.media_kind = IPODKIT_MEDIA_AUDIOBOOK;
        assert_eq!(ipodkit_edit_track(h, added.dbid, &e), IPODKIT_OK);
        ipodkit_close(h);
    }
    let added_pid = f.ipod.database().unwrap().tracks.iter().max_by_key(|t| t.id).unwrap().dbid as i64;
    assert_eq!(sql_kind(&f.ipod, added_pid), (8, 0, 1, 0, 1, 1, false));
}
