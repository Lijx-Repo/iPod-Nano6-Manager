//! AAC/M4A: lectura y alta sobre una copia (testdata/, no incluido en git).
//! testdata/audio/sleep_away.m4a se genera desde sleep_away.mp3 con el codificador AAC de Windows.

use ipodkit::audio::{AudioKind, TrackInfo};
use ipodkit::writer::DbFile;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

const RND: &[u8; 23] = &hashab::LIBGPOD_RND;

fn m4a() -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/audio/sleep_away.m4a");
    p.exists().then_some(p)
}

#[test]
fn lee_m4a() {
    let Some(p) = m4a() else { return };
    let info = TrackInfo::from_file(&p).unwrap();
    eprintln!("{info:?}");
    assert_eq!(info.kind, AudioKind::M4a);
    assert_eq!(info.sample_rate, 44100);
    assert_eq!(info.channels, 2);
    assert!(info.bitrate_kbps > 64, "bitrate {}", info.bitrate_kbps);
    assert!((info.duration_ms as i64 - 200_568).abs() < 500, "duración {}", info.duration_ms);
}

struct Copy {
    ipod: Ipod,
    dir: PathBuf,
}
impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn copy(name: &str) -> Option<Copy> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !src.exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-aac-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ipod = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    Some(Copy { ipod, dir })
}

fn last_mhit(ipod: &Ipod) -> ipodkit::tree::Chunk {
    let raw = DbFile::parse(&std::fs::read(ipod.itunesdb_path().unwrap()).unwrap()).unwrap();
    let ds = raw.datasets.iter().find(|d| d.header_u32(12) == Some(1)).unwrap();
    ds.children()[0].children().last().unwrap().clone()
}

#[test]
fn anade_m4a_con_valores_de_aac() {
    let (Some(p), Some(c)) = (m4a(), copy("alta")) else { return };
    let ipod = &c.ipod;
    let mut info = TrackInfo::from_file(&p).unwrap();
    info.title = "Sleep Away (AAC)".into();
    let added = ipod.add_track(&p, &info, RND).unwrap();
    assert!(added.location.ends_with(".m4a"), "{}", added.location);
    let file = ipod.control_dir().join("Music").join(&added.location);
    assert_eq!(std::fs::metadata(file).unwrap().len(), std::fs::metadata(&p).unwrap().len());

    // mhit
    let t = last_mhit(ipod);
    assert_eq!(&t.header[0x18..0x1C], b" A4M", "marca 'M4A ' (u32 little-endian)");
    assert_eq!((t.header[0x1C], t.header[0x1D]), (0, 0));
    let db = ipod.database().unwrap();
    let tr = db.tracks.iter().find(|x| x.dbid == added.pid as u64).unwrap();
    assert_eq!(tr.title(), Some("Sleep Away (AAC)"));
    assert_eq!(tr.strings.get(&6).map(String::as_str), Some("Archivo de audio AAC"));
    assert_eq!(db.tracks.len(), 181);

    // SQLite
    let itlp = ipod.itlp_dir();
    let lib = Connection::open(itlp.join("Library.itdb")).unwrap();
    let fmt: i64 = lib.query_row("SELECT audio_format FROM avformat_info WHERE item_pid = ?", [added.pid], |r| r.get(0)).unwrap();
    assert_eq!(fmt, 502);
    let kind: i64 = lib.query_row("SELECT id FROM location_kind_map WHERE kind = 'Archivo de audio AAC'", [], |r| r.get(0)).unwrap();
    assert_eq!(kind, 2);
    let loc = Connection::open(itlp.join("Locations.itdb")).unwrap();
    let (ext, kid): (i64, i64) = loc
        .query_row("SELECT extension, kind_id FROM location WHERE item_pid = ?", [added.pid], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert_eq!((ext, kid), (u32::from_be_bytes(*b"M4A ") as i64, 2));

    // Un segundo AAC usa ya el primero como plantilla y la misma entrada de location_kind_map.
    info.title = "Sleep Away (AAC 2)".into();
    let added2 = ipod.add_track(&p, &info, RND).unwrap();
    let kid2: i64 = loc.query_row("SELECT kind_id FROM location WHERE item_pid = ?", [added2.pid], |r| r.get(0)).unwrap();
    assert_eq!(kid2, 2);
    let n: i64 = lib.query_row("SELECT COUNT(*) FROM location_kind_map", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 2);
    let t2 = last_mhit(ipod);
    assert_eq!((t2.header[0x1C], t2.header[0x1D]), (0, 0));

    // Un MP3 sigue usando un MP3 de plantilla.
    let mp3 = p.with_extension("mp3");
    let added3 = ipod.add_track(&mp3, &TrackInfo::from_file(&mp3).unwrap(), RND).unwrap();
    let t3 = last_mhit(ipod);
    assert_eq!(&t3.header[0x18..0x1C], b" 3PM");
    assert_eq!(t3.header[0x1D], 1);
    let kid3: i64 = loc.query_row("SELECT kind_id FROM location WHERE item_pid = ?", [added3.pid], |r| r.get(0)).unwrap();
    assert_eq!(kid3, 1);

    let ok: String = lib.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(ok, "ok");
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok);
    drop((lib, loc));
}
