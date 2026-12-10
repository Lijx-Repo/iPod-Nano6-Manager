//! The C API, called from Rust on a copy of the real database (testdata/, not in git).

use ipodkit::ffi::*;
use ipodkit::{hashab, Ipod};
use std::ffi::{c_char, CStr, CString};
use std::path::{Path, PathBuf};
use std::ptr;

struct Fixture {
    dir: PathBuf,
    ipod: *mut Ipod,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe { ipodkit_close(self.ipod) };
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn s(p: *const c_char) -> Option<String> {
    (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned())
}

fn last_error() -> String {
    s(ipodkit_last_error()).unwrap()
}

fn fixture(name: &str) -> Option<Fixture> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !src.join("iPod_Control/Artwork/ArtworkDB").exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-ffi-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    Ipod::open(src).unwrap().rewrite_copy(&dir, &hashab::LIBGPOD_RND).unwrap();
    let mut ipod = ptr::null_mut();
    assert_eq!(unsafe { ipodkit_open(c(dir.to_str().unwrap()).as_ptr(), &mut ipod) }, IPODKIT_OK);
    Some(Fixture { dir, ipod })
}

unsafe fn all_tracks(ipod: *const Ipod) -> Vec<(u64, Option<String>, Option<String>, u32)> {
    let mut l = ptr::null_mut();
    assert_eq!(ipodkit_list_tracks(ipod, &mut l), IPODKIT_OK);
    let mut v = Vec::new();
    for i in 0..ipodkit_tracks_count(l) {
        let mut t = std::mem::zeroed::<IpodkitTrack>();
        assert_eq!(ipodkit_tracks_get(l, i, &mut t), IPODKIT_OK);
        v.push((t.dbid, s(t.title), s(t.album), t.year));
    }
    ipodkit_tracks_free(l);
    v
}

unsafe fn verify(ipod: *const Ipod) {
    let (mut a, mut b) = (false, false);
    assert_eq!(ipodkit_verify(ipod, &mut a, &mut b), IPODKIT_OK);
    assert!(a && b);
}

#[test]
fn errors_and_arguments() {
    unsafe {
        assert_eq!(s(ipodkit_version()).as_deref(), Some(env!("CARGO_PKG_VERSION")));
        let mut ipod = ptr::null_mut();
        assert_eq!(ipodkit_open(ptr::null(), &mut ipod), IPODKIT_ERR_ARGUMENT);
        assert!(last_error().contains("root"));
        assert_eq!(ipodkit_open(c("Z:\\does\\not\\exist").as_ptr(), &mut ipod), IPODKIT_ERR_NOT_FOUND);
        assert!(ipod.is_null());
        assert!(last_error().contains("iPod_Control"), "{}", last_error());
        let bad = [0xFFu8, 0xFE, 0];
        assert_eq!(ipodkit_open(bad.as_ptr().cast(), &mut ipod), IPODKIT_ERR_ARGUMENT);
        assert_eq!(ipodkit_tracks_count(ptr::null()), 0);
        assert_eq!(ipodkit_list_tracks(ptr::null(), &mut ptr::null_mut()), IPODKIT_ERR_ARGUMENT);
        ipodkit_close(ptr::null_mut());
        ipodkit_tracks_free(ptr::null_mut());
        ipodkit_playlists_free(ptr::null_mut());
        ipodkit_string_free(ptr::null_mut());

        let Some(f) = fixture("errors") else { return };
        let mut t = std::mem::zeroed::<IpodkitTrack>();
        let mut l = ptr::null_mut();
        assert_eq!(ipodkit_list_tracks(f.ipod, &mut l), IPODKIT_OK);
        assert_eq!(last_error(), "");
        assert_eq!(ipodkit_tracks_get(l, 1_000_000, &mut t), IPODKIT_ERR_ARGUMENT);
        ipodkit_tracks_free(l);
        assert_eq!(ipodkit_remove_track(f.ipod, 12345), IPODKIT_ERR_NOT_FOUND);
        let mut e = std::mem::zeroed::<IpodkitTrackEdit>();
        ipodkit_track_edit_init(&mut e);
        e.year = -5;
        let dbid = all_tracks(f.ipod)[0].0;
        assert_eq!(ipodkit_edit_track(f.ipod, dbid, &e), IPODKIT_ERR_ARGUMENT);
        ipodkit_track_edit_init(&mut e);
        let missing = c("Z:\\does\\not\\exist.jpg");
        e.artwork_path = missing.as_ptr();
        assert_eq!(ipodkit_edit_track(f.ipod, dbid, &e), IPODKIT_ERR_IO);
        let empty = c("");
        ipodkit_track_edit_init(&mut e);
        e.title = empty.as_ptr();
        assert_eq!(ipodkit_edit_track(f.ipod, dbid, &e), IPODKIT_ERR_FORMAT);
        verify(f.ipod);
    }
}

#[test]
fn read_tracks_and_device() {
    let Some(f) = fixture("read") else { return };
    unsafe {
        let ipod = &*f.ipod;
        let db = ipod.database().unwrap();
        let mut l = ptr::null_mut();
        assert_eq!(ipodkit_list_tracks(f.ipod, &mut l), IPODKIT_OK);
        assert_eq!(ipodkit_tracks_count(l), db.tracks.len());
        for (i, r) in db.tracks.iter().enumerate() {
            let mut t = std::mem::zeroed::<IpodkitTrack>();
            assert_eq!(ipodkit_tracks_get(l, i, &mut t), IPODKIT_OK);
            assert_eq!((t.id, t.dbid, t.year, t.length_ms), (r.id, r.dbid, r.year, r.length_ms));
            assert_eq!(s(t.title).as_deref(), r.title());
            assert_eq!(s(t.album).as_deref(), r.album());
            assert_eq!(s(t.ipod_path).as_deref(), r.ipod_path());
            let file = PathBuf::from(s(t.file_path).unwrap());
            assert!(file.starts_with(&f.dir) && file.to_string_lossy().contains("Music"), "{}", file.display());
            assert!(matches!(s(t.filetype).as_deref(), Some("MP3") | Some("M4A")), "{:?}", s(t.filetype));
        }
        ipodkit_tracks_free(l);

        let title = db.tracks[5].title().unwrap().to_uppercase();
        assert_eq!(ipodkit_find_tracks(f.ipod, c(&title).as_ptr(), &mut l), IPODKIT_OK);
        assert!(ipodkit_tracks_count(l) >= 1);
        ipodkit_tracks_free(l);

        let (mut model, mut serial) = (ptr::null_mut(), ptr::null_mut());
        assert_eq!(ipodkit_device_info(f.ipod, &mut model, &mut serial), IPODKIT_OK);
        assert!(s(model).unwrap().contains("nano"));
        assert!(!s(serial).unwrap().is_empty());
        ipodkit_string_free(model);
        ipodkit_string_free(serial);
        verify(f.ipod);
    }
}

#[test]
fn add_edit_playlists_and_remove() {
    let Some(f) = fixture("cycle") else { return };
    let mp3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/audio/sleep_away.mp3");
    if !mp3.exists() {
        return;
    }
    unsafe {
        let before = all_tracks(f.ipod);

        // Add.
        let mut added = std::mem::zeroed::<IpodkitAdded>();
        let path = c(mp3.to_str().unwrap());
        assert_eq!(ipodkit_add_track(f.ipod, path.as_ptr(), c("FFI test").as_ptr(), ptr::null(), &mut added), IPODKIT_OK, "{}", last_error());
        let now = all_tracks(f.ipod);
        assert_eq!(now.len(), before.len() + 1);
        assert!(now.iter().any(|t| t.0 == added.dbid && t.1.as_deref() == Some("FFI test")));
        verify(f.ipod);

        // Edit.
        let mut e = std::mem::zeroed::<IpodkitTrackEdit>();
        ipodkit_track_edit_init(&mut e);
        let (album, empty) = (c("FFI album (ü)"), c(""));
        e.album = album.as_ptr();
        e.comment = empty.as_ptr();
        e.year = 2001;
        e.artwork_path = empty.as_ptr();
        assert_eq!(ipodkit_edit_track(f.ipod, added.dbid, &e), IPODKIT_OK, "{}", last_error());
        let t = all_tracks(f.ipod).into_iter().find(|t| t.0 == added.dbid).unwrap();
        assert_eq!((t.1.as_deref(), t.2.as_deref(), t.3), (Some("FFI test"), Some("FFI album (ü)"), 2001));
        verify(f.ipod);

        // Playlists.
        let mut id = 0u64;
        assert_eq!(ipodkit_playlist_create(f.ipod, c("FFI playlist").as_ptr(), &mut id), IPODKIT_OK, "{}", last_error());
        let ids = [added.dbid, before[0].0, added.dbid];
        let mut n = 0usize;
        assert_eq!(ipodkit_playlist_add_tracks(f.ipod, id, ids.as_ptr(), ids.len(), &mut n), IPODKIT_OK);
        assert_eq!(n, 2);
        assert_eq!(ipodkit_playlist_rename(f.ipod, id, c("FFI playlist 2").as_ptr()), IPODKIT_OK);
        let mut pl = ptr::null_mut();
        assert_eq!(ipodkit_list_playlists(f.ipod, &mut pl), IPODKIT_OK);
        let mut found = false;
        for i in 0..ipodkit_playlists_count(pl) {
            let mut p = std::mem::zeroed::<IpodkitPlaylist>();
            assert_eq!(ipodkit_playlists_get(pl, i, &mut p), IPODKIT_OK);
            if i == 0 {
                assert!(p.is_master);
            }
            if p.id == id {
                found = true;
                assert_eq!(s(p.name).as_deref(), Some("FFI playlist 2"));
                assert_eq!(std::slice::from_raw_parts(p.tracks, p.track_count), &[added.dbid, before[0].0]);
            }
        }
        ipodkit_playlists_free(pl);
        assert!(found);
        assert_eq!(ipodkit_playlist_remove_tracks(f.ipod, id, ids.as_ptr(), 1, &mut n), IPODKIT_OK);
        assert_eq!(n, 1);
        assert_eq!(ipodkit_playlist_add_tracks(f.ipod, id, ptr::null(), 0, ptr::null_mut()), IPODKIT_OK);
        assert_eq!(ipodkit_playlist_add_tracks(f.ipod, id, ptr::null(), 3, ptr::null_mut()), IPODKIT_ERR_ARGUMENT);
        verify(f.ipod);

        // Remove the track (it also leaves the playlist), then the playlist.
        assert_eq!(ipodkit_remove_track(f.ipod, added.dbid), IPODKIT_OK, "{}", last_error());
        assert_eq!(all_tracks(f.ipod), before);
        assert_eq!(ipodkit_playlist_delete(f.ipod, id), IPODKIT_OK);
        assert_eq!(ipodkit_playlist_delete(f.ipod, id), IPODKIT_ERR_NOT_FOUND);
        verify(f.ipod);
    }
}
