//! Revisar y reparar sobre una copia de la base real (testdata/, no incluida en git).

use ipodkit::artwork::ArtworkDb;
use ipodkit::check::{OrphanAction, Problem, RepairOptions};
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

fn mp3() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/audio/sleep_away.mp3")
}

fn audio_path(ipod: &Ipod, ipod_path: &str) -> PathBuf {
    let mut p = ipod.root.clone();
    p.extend(ipod_path.split(':').filter(|c| !c.is_empty()));
    p
}

fn fixture(name: &str) -> Option<Fixture> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !src.join("iPod_Control/Artwork/ArtworkDB").exists() || !mp3().exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-check-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ipod = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    for t in ipod.database().unwrap().tracks {
        let p = audio_path(&ipod, t.ipod_path().unwrap());
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"audio").unwrap();
    }
    Some(Fixture { ipod, dir })
}

fn kinds(v: &[Problem]) -> Vec<&'static str> {
    let mut k: Vec<&str> = v
        .iter()
        .map(|p| match p {
            Problem::BadSignature { .. } => "firma",
            Problem::OrphanAudio { .. } => "huérfano",
            Problem::MissingAudio { .. } => "sin audio",
            Problem::UnusedArtwork { .. } => "portada sin usar",
            Problem::BrokenArtwork { .. } => "portada rota",
            Problem::PlaylistDanglingTracks { .. } => "lista con huecos",
            Problem::PlaylistHidden { .. } => "lista oculta",
            Problem::AlbumCountWrong { .. } => "recuento",
            Problem::TrackMismatch { .. } => "desajuste",
            Problem::BrokenReference { .. } => "referencia rota",
            Problem::SqliteCorrupt { .. } => "sqlite",
        })
        .collect();
    k.dedup();
    k
}

fn images(ipod: &Ipod) -> usize {
    ArtworkDb::parse(&std::fs::read(ipod.artwork_dir().join("ArtworkDB")).unwrap()).unwrap().images().len()
}

#[test]
fn la_base_de_itunes_solo_tiene_portadas_sobrantes() {
    let Some(f) = fixture("base") else { return };
    let p = f.ipod.check().unwrap();
    assert_eq!(kinds(&p), ["portada sin usar"], "{p:#?}");
    assert_eq!(p.len(), 9);
    // Repararla las quita y deja la base limpia; el resto de portadas sigue legible.
    let n = images(&f.ipod);
    let r = f.ipod.repair(&RepairOptions::default(), RND).unwrap();
    assert_eq!(r.fixed.len(), 9);
    assert!(r.remaining.is_empty(), "{:#?}", r.remaining);
    assert_eq!(images(&f.ipod), n - 9);
    for t in f.ipod.database().unwrap().tracks.iter().filter(|t| t.artwork_id != 0) {
        assert!(f.ipod.track_artwork(t.dbid, 0).unwrap().is_some());
    }
    assert!(f.ipod.check().unwrap().is_empty());
}

#[test]
fn detecta_y_repara_cada_problema() {
    let Some(f) = fixture("todo") else { return };
    let ipod = &f.ipod;
    let db = ipod.database().unwrap();
    let music = ipod.control_dir().join("Music");

    // Huérfanos: uno adoptable (MP3 de verdad) y uno que no.
    let adoptable = music.join("F00").join("ZZZZ.mp3");
    std::fs::copy(mp3(), &adoptable).unwrap();
    let junk = music.join("F01").join("basura.bin");
    std::fs::write(&junk, b"no soy audio").unwrap();
    // Canción sin audio.
    let lost = db.tracks[7].clone();
    std::fs::remove_file(audio_path(ipod, lost.ipod_path().unwrap())).unwrap();
    // Lista oculta y lista con una entrada de una canción que no existe.
    let hidden = ipod.create_playlist("Oculta", RND).unwrap();
    Connection::open(ipod.itlp_dir().join("Dynamic.itdb"))
        .unwrap()
        .execute("DELETE FROM container_ui WHERE container_pid = ?", [hidden as i64])
        .unwrap();
    let holey = ipod.create_playlist("Con huecos", RND).unwrap();
    ipod.add_to_playlist(holey, &[db.tracks[0].dbid, db.tracks[1].dbid], RND).unwrap();
    let lib = Connection::open(ipod.itlp_dir().join("Library.itdb")).unwrap();
    lib.execute(
        "INSERT INTO item_to_container (item_pid, container_pid, physical_order) VALUES (123456789, ?, 5)",
        [holey as i64],
    )
    .unwrap();
    // Recuento de álbum mal.
    lib.execute("UPDATE album SET item_count = 99 WHERE pid = (SELECT MIN(pid) FROM album)", []).unwrap();
    drop(lib);
    // Portada rota (escribiendo iTunesCDB sin firmar: además, firma mala).
    let broken = db.tracks.iter().find(|t| t.artwork_id != 0).unwrap().clone();
    let path = ipod.itunesdb_path().unwrap();
    let mut raw = DbFile::parse(&std::fs::read(&path).unwrap()).unwrap();
    let ds = raw.datasets.iter_mut().find(|d| d.header_u32(12) == Some(1)).unwrap();
    let t = ds.children_mut().unwrap()[0]
        .children_mut()
        .unwrap()
        .iter_mut()
        .find(|t| t.header[0x70..0x78] == broken.dbid.to_le_bytes())
        .unwrap();
    t.header[0x160..0x164].copy_from_slice(&9999u32.to_le_bytes());
    std::fs::write(&path, raw.to_file(None).unwrap()).unwrap();

    let p = ipod.check().unwrap();
    for k in ["firma", "huérfano", "sin audio", "portada sin usar", "portada rota", "lista con huecos", "lista oculta", "recuento"] {
        assert!(kinds(&p).contains(&k), "falta '{k}' en {:#?}", kinds(&p));
    }
    assert!(!kinds(&p).contains(&"desajuste") && !kinds(&p).contains(&"sqlite"));
    assert_eq!(p.iter().filter(|p| matches!(p, Problem::OrphanAudio { .. })).count(), 2);

    // 1. Opciones por defecto: queda lo que necesita opciones.
    let r = ipod.repair(&RepairOptions::default(), RND).unwrap();
    assert_eq!(kinds(&r.remaining), ["huérfano", "sin audio"], "{:#?}", r.remaining);
    assert!(adoptable.exists() && junk.exists());
    let t = ipod.database().unwrap().tracks.into_iter().find(|t| t.dbid == broken.dbid).unwrap();
    assert_eq!(t.artwork_id, 0);
    assert!(ipod.playlists().unwrap().iter().any(|p| p.id == hidden));
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok);

    // 2. Adoptar huérfanos y quitar canciones sin audio: la basura no se puede adoptar.
    let n = ipod.database().unwrap().tracks.len();
    let r = ipod.repair(&RepairOptions { orphans: OrphanAction::Adopt, remove_missing: true }, RND).unwrap();
    assert_eq!(r.adopted.len(), 1);
    assert_eq!(r.adopted[0].0, adoptable);
    assert!(!adoptable.exists(), "el original adoptado se borra (se ha copiado con otro nombre)");
    let db2 = ipod.database().unwrap();
    assert_eq!(db2.tracks.len(), n + 1 - 1);
    assert!(db2.tracks.iter().all(|t| t.dbid != lost.dbid));
    assert!(db2.tracks.iter().any(|t| t.id == r.adopted[0].1 && t.title() == Some("Sleep Away")));
    assert_eq!(r.remaining, vec![Problem::OrphanAudio { path: junk.clone(), size: 12 }]);

    // 3. Borrar huérfanos: queda limpia.
    let r = ipod.repair(&RepairOptions { orphans: OrphanAction::Delete, remove_missing: false }, RND).unwrap();
    assert!(r.remaining.is_empty(), "{:#?}", r.remaining);
    assert!(!junk.exists());
    assert!(ipod.check().unwrap().is_empty());
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok);
}

#[test]
fn revisar_y_reparar_desde_c() {
    let Some(f) = fixture("c") else { return };
    let orphan = f.ipod.control_dir().join("Music").join("F02").join("SUELTO.bin");
    std::fs::write(&orphan, b"x").unwrap();
    let expected = f.ipod.check().unwrap();
    unsafe {
        let mut h = ptr::null_mut();
        let root = CString::new(f.dir.to_str().unwrap()).unwrap();
        assert_eq!(ipodkit_open(root.as_ptr(), &mut h), IPODKIT_OK);
        let mut list = ptr::null_mut();
        assert_eq!(ipodkit_check(h, &mut list), IPODKIT_OK);
        assert_eq!(ipodkit_problems_count(list), expected.len());
        let (mut orphans, mut unused) = (0, 0);
        for i in 0..ipodkit_problems_count(list) {
            let mut p = std::mem::zeroed::<IpodkitProblem>();
            assert_eq!(ipodkit_problems_get(list, i, &mut p), IPODKIT_OK);
            assert!(!p.description.is_null());
            match p.kind {
                IPODKIT_PROBLEM_ORPHAN_AUDIO => {
                    orphans += 1;
                    assert!(!p.fixable && p.fixable_with_option);
                    let path = std::ffi::CStr::from_ptr(p.path).to_str().unwrap();
                    assert_eq!(Path::new(path), orphan);
                }
                IPODKIT_PROBLEM_UNUSED_ARTWORK => {
                    unused += 1;
                    assert!(p.fixable && !p.fixable_with_option && p.path.is_null());
                }
                k => panic!("problema inesperado {k}"),
            }
        }
        assert_eq!((orphans, unused), (1, 9));
        ipodkit_problems_free(list);

        assert_eq!(ipodkit_repair(h, 7, false, ptr::null_mut(), ptr::null_mut()), IPODKIT_ERR_ARGUMENT);
        let mut fixed = 0usize;
        let mut rest = ptr::null_mut();
        assert_eq!(ipodkit_repair(h, IPODKIT_ORPHANS_KEEP, false, &mut fixed, &mut rest), IPODKIT_OK);
        assert_eq!((fixed, ipodkit_problems_count(rest)), (9, 1));
        ipodkit_problems_free(rest);
        assert_eq!(ipodkit_repair(h, IPODKIT_ORPHANS_DELETE, false, &mut fixed, &mut rest), IPODKIT_OK);
        assert_eq!((fixed, ipodkit_problems_count(rest)), (1, 0));
        ipodkit_problems_free(rest);
        ipodkit_close(h);
    }
    assert!(!orphan.exists());
}
