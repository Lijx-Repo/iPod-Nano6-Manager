//! Carátulas: lectura/escritura de ArtworkDB y alta de una canción con portada
//! (sobre una copia de testdata/nano6g, no incluida en git).

use ipodkit::artwork::{rgb565_to_image, ArtworkDb};
use ipodkit::audio::TrackInfo;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::path::Path;

fn src() -> Option<Ipod> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    p.join("iPod_Control/Artwork/ArtworkDB").exists().then(|| Ipod::open(p).unwrap())
}

#[test]
fn artworkdb_ida_y_vuelta_identica() {
    let Some(ipod) = src() else { return };
    let bytes = std::fs::read(ipod.artwork_dir().join("ArtworkDB")).unwrap();
    let db = ArtworkDb::parse(&bytes).unwrap();
    assert_eq!(db.to_bytes(), bytes);
    assert_eq!(db.images().len(), 51);
    assert_eq!(db.next_id(), 164);
}

#[test]
fn formatos_del_nano6g() {
    let Some(ipod) = src() else { return };
    let db = ArtworkDb::parse(&std::fs::read(ipod.artwork_dir().join("ArtworkDB")).unwrap()).unwrap();
    let mut f: Vec<(u32, u32, u32)> = db.formats().unwrap().iter().map(|f| (f.id, f.width, f.height)).collect();
    f.sort();
    assert_eq!(f, vec![(1073, 240, 240), (1074, 50, 50), (1085, 88, 88), (1089, 58, 58)]);
}

#[test]
fn anade_cancion_con_portada() {
    let Some(ipod) = src() else { return };
    let mp3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/audio/sleep_away.mp3");
    if !mp3.exists() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-art-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let copy = ipod.rewrite_copy(&dir, &hashab::LIBGPOD_RND).unwrap();

    // Portada de origen: la imagen 240x240 de la primera carátula del iPod, en PNG.
    let art = ArtworkDb::parse(&std::fs::read(copy.artwork_dir().join("ArtworkDB")).unwrap()).unwrap();
    let first_id = art.images()[0].header_u32(0x10).unwrap();
    let (w, h, px) = art.read_image(&copy.artwork_dir(), first_id, 1073).unwrap();
    let mut png = Vec::new();
    rgb565_to_image(w, h, &px)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let sizes_before: Vec<u64> = ["F1073_1", "F1074_1", "F1085_1", "F1089_1"]
        .iter()
        .map(|f| std::fs::metadata(copy.artwork_dir().join(format!("{f}.ithmb"))).unwrap().len())
        .collect();

    let mut info = TrackInfo::from_file(&mp3).unwrap();
    info.artwork = Some(png.clone());
    let added = copy.add_track(&mp3, &info, &hashab::LIBGPOD_RND).unwrap();

    // ArtworkDB: una imagen más, con el id que tocaba y enlazada a la canción.
    let art = ArtworkDb::parse(&std::fs::read(copy.artwork_dir().join("ArtworkDB")).unwrap()).unwrap();
    assert_eq!(art.images().len(), 52);
    assert_eq!(art.next_id(), 165);
    let mhii = art.images().last().unwrap();
    assert_eq!(mhii.header_u32(0x10), Some(164));
    assert_eq!(u64::from_le_bytes(mhii.header[0x14..0x1C].try_into().unwrap()), added.pid as u64);
    assert_eq!(mhii.header_u32(0x30), Some(png.len() as u32 + 1));

    // Cada .ithmb crece exactamente una imagen.
    for (f, (before, size)) in ["F1073_1", "F1074_1", "F1085_1", "F1089_1"]
        .iter()
        .zip(sizes_before.iter().zip([115200u64, 5000, 15488, 6728]))
    {
        let now = std::fs::metadata(copy.artwork_dir().join(format!("{f}.ithmb"))).unwrap().len();
        assert_eq!(now, before + size, "{f}");
    }

    // La versión 240x240 es idéntica a la de origen (mismo tamaño: sin reescalar).
    let (_, _, new_px) = art.read_image(&copy.artwork_dir(), 164, 1073).unwrap();
    assert!(new_px == px, "la imagen 240x240 guardada no coincide con la de origen");

    // mhit y SQLite apuntan a la imagen.
    let db = copy.database().unwrap();
    let t = db.tracks.iter().find(|t| t.dbid == added.pid as u64).unwrap();
    assert_eq!(t.title(), Some("Sleep Away"));
    let lib = Connection::open(copy.itlp_dir().join("Library.itdb")).unwrap();
    let (status, cache): (i64, i64) = lib
        .query_row("SELECT artwork_status, artwork_cache_id FROM item WHERE pid = ?", [added.pid], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert_eq!((status, cache), (1, 164));
    let file = std::fs::read(copy.itunesdb_path().unwrap()).unwrap();
    let raw = ipodkit::writer::DbFile::parse(&file).unwrap();
    let mhit = raw.datasets.iter().find(|d| d.header_u32(12) == Some(1)).unwrap().children()[0].children().last().unwrap().clone();
    assert_eq!(mhit.header_u32(0x160), Some(164));
    assert_eq!(mhit.header[0xA4], 1);
    assert_eq!(mhit.header_u32(0x80), Some(png.len() as u32));

    let v = copy.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok);
    drop(lib);
    let _ = std::fs::remove_dir_all(&dir);
}
