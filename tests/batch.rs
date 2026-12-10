//! Lotes sobre una copia de la base real (testdata/, no incluida en git).

use ipodkit::audio::TrackInfo;
use ipodkit::edit::TrackEdit;
use ipodkit::ffi::*;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Instant;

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

fn mp3() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/audio/sleep_away.mp3")
}

fn fixture(name: &str) -> Option<Fixture> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !src.join("iPod_Control/Artwork/ArtworkDB").exists() || !mp3().exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-batch-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ipod = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    // Audio de mentira para las canciones existentes (la copia no lleva música).
    for t in ipod.database().unwrap().tracks {
        let p = audio_path(&ipod, t.ipod_path().unwrap());
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"audio").unwrap();
    }
    Some(Fixture { ipod, dir })
}

fn audio_path(ipod: &Ipod, ipod_path: &str) -> PathBuf {
    let mut p = ipod.root.clone();
    p.extend(ipod_path.split(':').filter(|c| !c.is_empty()));
    p
}

/// Contenido de la base (iTunes y Artwork) para comparar.
fn base(ipod: &Ipod) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, d: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.insert(p.strip_prefix(base).unwrap().to_path_buf(), std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&ipod.control_dir(), &ipod.itunes_dir(), &mut out);
    walk(&ipod.control_dir(), &ipod.artwork_dir(), &mut out);
    out
}

fn music_files(ipod: &Ipod) -> usize {
    std::fs::read_dir(ipod.control_dir().join("Music"))
        .unwrap()
        .map(|d| std::fs::read_dir(d.unwrap().path()).unwrap().count())
        .sum()
}

fn info(title: &str) -> TrackInfo {
    let mut i = TrackInfo::from_file(&mp3()).unwrap();
    i.title = title.into();
    i
}

fn check(ipod: &Ipod) {
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok, "{v:?}");
    let c = Connection::open(ipod.itlp_dir().join("Library.itdb")).unwrap();
    let n: i64 = c.query_row("SELECT COUNT(*) FROM item", [], |r| r.get(0)).unwrap();
    assert_eq!(n as usize, ipod.database().unwrap().tracks.len());
    let ok: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(ok, "ok");
}

#[test]
fn confirmar_escribe_todo_de_una_vez() {
    let Some(f) = fixture("confirmar") else { return };
    let ipod = &f.ipod;
    let n0 = ipod.database().unwrap().tracks.len();
    let victim = ipod.database().unwrap().tracks[3].clone();
    let victim_audio = audio_path(ipod, victim.ipod_path().unwrap());
    let base0 = base(ipod);
    let music0 = music_files(ipod);

    let t = Instant::now();
    let b = ipod.batch().unwrap();
    let mut added = Vec::new();
    for i in 0..10 {
        added.push(b.add_track(&mp3(), &info(&format!("Lote {i}")), RND).unwrap());
    }
    b.edit_track(added[0].pid as u64, &TrackEdit { album: Some(Some("Álbum del lote".into())), ..Default::default() }, RND)
        .unwrap();
    let pl = b.create_playlist("Lista del lote", RND).unwrap();
    let ids: Vec<u64> = added.iter().map(|a| a.pid as u64).collect();
    assert_eq!(b.add_to_playlist(pl, &ids, RND).unwrap(), 10);
    b.remove_track(victim.dbid, RND).unwrap();

    // Antes de confirmar el iPod sigue igual, salvo el audio nuevo; el borrado sigue ahí.
    assert_eq!(base(ipod), base0);
    assert_eq!(ipod.database().unwrap().tracks.len(), n0);
    assert_eq!(music_files(ipod), music0 + 10);
    assert!(victim_audio.exists());
    assert_eq!(b.database().unwrap().tracks.len(), n0 + 10 - 1);
    let work = b.work_dir().to_path_buf();

    let s = b.commit().unwrap();
    let batch_time = t.elapsed();
    assert!(!work.exists());
    assert_eq!(s.audio_deleted, 1);
    assert!(s.written.iter().any(|p| p.ends_with("iTunesCDB")));
    assert!(s.written.last().unwrap().ends_with("iTunesCDB"), "{:?}", s.written);
    assert!(!victim_audio.exists());
    assert_eq!(music_files(ipod), music0 + 10 - 1);
    let db = ipod.database().unwrap();
    assert_eq!(db.tracks.len(), n0 + 9);
    assert!(db.tracks.iter().all(|t| t.dbid != victim.dbid));
    assert_eq!(ipod.track_tags(added[0].pid as u64).unwrap().album.as_deref(), Some("Álbum del lote"));
    let p = ipod.playlists().unwrap().into_iter().find(|p| p.id == pl).unwrap();
    assert_eq!(p.tracks, ids);
    check(ipod);

    // Lo mismo sin lote, para comparar.
    let t = Instant::now();
    for i in 0..10 {
        ipod.add_track(&mp3(), &info(&format!("Sin lote {i}")), RND).unwrap();
    }
    eprintln!("10 canciones: con lote {batch_time:?} (incluye edición, lista y borrado), sin lote {:?}", t.elapsed());
    check(ipod);
}

#[test]
fn cancelar_o_soltar_deja_el_ipod_igual() {
    let Some(f) = fixture("cancelar") else { return };
    let ipod = &f.ipod;
    let base0 = base(ipod);
    let music0 = music_files(ipod);
    let victim = ipod.database().unwrap().tracks[0].clone();
    let victim_audio = audio_path(ipod, victim.ipod_path().unwrap());

    let b = ipod.batch().unwrap();
    b.add_track(&mp3(), &info("Cancelada 1"), RND).unwrap();
    b.add_track(&mp3(), &info("Cancelada 2"), RND).unwrap();
    b.remove_track(victim.dbid, RND).unwrap();
    b.create_playlist("Cancelada", RND).unwrap();
    assert_eq!(music_files(ipod), music0 + 2);
    let work = b.work_dir().to_path_buf();
    b.abort().unwrap();
    assert!(!work.exists());
    assert_eq!(base(ipod), base0);
    assert_eq!(music_files(ipod), music0);
    assert!(victim_audio.exists());

    // Soltarlo sin confirmar equivale a cancelar.
    {
        let b = ipod.batch().unwrap();
        b.add_track(&mp3(), &info("Soltada"), RND).unwrap();
        assert_eq!(music_files(ipod), music0 + 1);
    }
    assert_eq!(base(ipod), base0);
    assert_eq!(music_files(ipod), music0);

    // Lote vacío: no escribe nada.
    let s = ipod.batch().unwrap().commit().unwrap();
    assert!(s.written.is_empty() && s.removed.is_empty() && s.audio_deleted == 0);
    assert_eq!(base(ipod), base0);

    // No se pueden anidar.
    let b = ipod.batch().unwrap();
    assert!(b.batch().is_err());
}

#[test]
fn anadir_y_borrar_en_el_mismo_lote() {
    let Some(f) = fixture("mismo") else { return };
    let ipod = &f.ipod;
    let music0 = music_files(ipod);
    let n0 = ipod.database().unwrap().tracks.len();
    let b = ipod.batch().unwrap();
    let a = b.add_track(&mp3(), &info("Efímera"), RND).unwrap();
    assert_eq!(music_files(ipod), music0 + 1);
    b.remove_track(a.pid as u64, RND).unwrap();
    assert_eq!(music_files(ipod), music0, "el audio de una canción añadida y borrada en el lote se quita en el momento");
    let s = b.commit().unwrap();
    assert_eq!(s.audio_deleted, 0);
    assert_eq!(ipod.database().unwrap().tracks.len(), n0);
    check(ipod);
}

#[test]
fn lote_desde_c() {
    let Some(f) = fixture("c") else { return };
    let n0 = f.ipod.database().unwrap().tracks.len();
    let base0 = base(&f.ipod);
    unsafe {
        let mut h = ptr::null_mut();
        let root = CString::new(f.dir.to_str().unwrap()).unwrap();
        assert_eq!(ipodkit_open(root.as_ptr(), &mut h), IPODKIT_OK);
        let path = CString::new(mp3().to_str().unwrap()).unwrap();

        // Cancelado.
        let mut b = ptr::null_mut();
        assert_eq!(ipodkit_batch_begin(h, &mut b), IPODKIT_OK);
        let w = ipodkit_batch_ipod(b);
        assert!(!w.is_null() && w != h as *const _);
        assert_eq!(ipodkit_add_track(w, path.as_ptr(), ptr::null(), ptr::null(), ptr::null_mut()), IPODKIT_OK);
        assert_eq!(ipodkit_batch_abort(b), IPODKIT_OK);
        assert_eq!(base(&f.ipod), base0);

        // Confirmado.
        assert_eq!(ipodkit_batch_begin(h, &mut b), IPODKIT_OK);
        let w = ipodkit_batch_ipod(b);
        for _ in 0..3 {
            assert_eq!(ipodkit_add_track(w, path.as_ptr(), ptr::null(), ptr::null(), ptr::null_mut()), IPODKIT_OK);
        }
        let mut wb = ptr::null_mut();
        assert_eq!(ipodkit_batch_begin(w, &mut wb), IPODKIT_ERR_FORMAT);
        assert_eq!(ipodkit_batch_commit(b), IPODKIT_OK);
        assert_eq!(f.ipod.database().unwrap().tracks.len(), n0 + 3);
        assert_eq!(ipodkit_batch_commit(ptr::null_mut()), IPODKIT_ERR_ARGUMENT);
        assert_eq!(ipodkit_batch_abort(ptr::null_mut()), IPODKIT_OK);
        assert!(ipodkit_batch_ipod(ptr::null()).is_null());
        ipodkit_close(h);
    }
    check(&f.ipod);
}
