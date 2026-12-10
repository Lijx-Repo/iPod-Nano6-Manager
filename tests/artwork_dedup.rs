//! Reutilización de portadas (testdata/, no incluido en git).

use ipodkit::artwork::{render_rgb565, rgb565_distance, ArtworkDb};
use ipodkit::audio::TrackInfo;
use ipodkit::Ipod;
use std::path::Path;

fn data() -> Option<(Ipod, Vec<u8>)> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata");
    let mp3 = base.join("audio/sleep_away.mp3");
    let src = base.join("nano6g");
    if !mp3.exists() || !src.join("iPod_Control/Artwork/ArtworkDB").exists() {
        return None;
    }
    let cover = TrackInfo::from_file(&mp3).unwrap().artwork.unwrap();
    Some((Ipod::open(src).unwrap(), cover))
}

/// Exploración: distancia del JPEG de "Sleep Away" a cada imagen guardada por iTunes (50x50).
#[test]
fn distancias_portada_sleep_away() {
    let Some((ipod, cover)) = data() else { return };
    let db = ArtworkDb::parse(&std::fs::read(ipod.artwork_dir().join("ArtworkDB")).unwrap()).unwrap();
    let ours = render_rgb565(&image::load_from_memory(&cover).unwrap(), 50, 50);
    let mut d: Vec<(f64, u32, u32)> = db
        .images()
        .iter()
        .map(|m| {
            let id = m.header_u32(0x10).unwrap();
            let (_, _, px) = db.read_image(&ipod.artwork_dir(), id, 1074).unwrap();
            (rgb565_distance(&ours, &px), id, m.header_u32(0x30).unwrap())
        })
        .collect();
    d.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    for (dist, id, size) in d.iter().take(5) {
        eprintln!("imagen {id}: distancia {dist:.2}, tamaño original+1 {size}");
    }
    assert_eq!(d[0].1, 101, "la más parecida debería ser la de Bob Acri");
    assert!(d[0].0 < ipodkit::artwork::MATCH_THRESHOLD && d[1].0 > ipodkit::artwork::MATCH_THRESHOLD);
}

#[test]
fn encuentra_la_portada_de_itunes() {
    let Some((ipod, cover)) = data() else { return };
    let db = ArtworkDb::parse(&std::fs::read(ipod.artwork_dir().join("ArtworkDB")).unwrap()).unwrap();
    assert_eq!(db.find_existing(&ipod.artwork_dir(), &cover, &[]).unwrap(), Some(101));
    // Otra imagen (la misma portada re-codificada en PNG) no tiene el mismo tamaño original.
    let png = {
        let mut v = Vec::new();
        image::load_from_memory(&cover).unwrap().write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
        v
    };
    assert_eq!(db.find_existing(&ipod.artwork_dir(), &png, &[]).unwrap(), None);
}

#[test]
fn anadir_reutiliza_la_portada() {
    let Some((ipod, _)) = data() else { return };
    let mp3 = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/audio/sleep_away.mp3");
    let dir = std::env::temp_dir().join(format!("ipodkit-dedup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let copy = ipod.rewrite_copy(&dir, &ipodkit::hashab::LIBGPOD_RND).unwrap();
    let files = ["ArtworkDB", "F1073_1.ithmb", "F1074_1.ithmb", "F1085_1.ithmb", "F1089_1.ithmb"];
    let before: Vec<Vec<u8>> = files.iter().map(|f| std::fs::read(copy.artwork_dir().join(f)).unwrap()).collect();

    let info = TrackInfo::from_file(&mp3).unwrap();
    let added = copy.add_track(&mp3, &info, &ipodkit::hashab::LIBGPOD_RND).unwrap();
    assert_eq!(added.artwork, Some((101, true)));

    // Ni ArtworkDB ni los .ithmb cambian.
    for (f, b) in files.iter().zip(&before) {
        assert!(&std::fs::read(copy.artwork_dir().join(f)).unwrap() == b, "{f} ha cambiado");
    }
    // La canción apunta a la imagen 101 en iTunesCDB y en SQLite.
    let raw = ipodkit::writer::DbFile::parse(&std::fs::read(copy.itunesdb_path().unwrap()).unwrap()).unwrap();
    let mhit = raw.datasets.iter().find(|d| d.header_u32(12) == Some(1)).unwrap().children()[0].children().last().unwrap().clone();
    assert_eq!(mhit.header_u32(0x160), Some(101));
    assert_eq!(mhit.header[0xA4], 1);
    {
        let lib = rusqlite::Connection::open(copy.itlp_dir().join("Library.itdb")).unwrap();
        let cache: i64 = lib.query_row("SELECT artwork_cache_id FROM item WHERE pid = ?", [added.pid], |r| r.get(0)).unwrap();
        assert_eq!(cache, 101);
    }
    let v = copy.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok);
    let _ = std::fs::remove_dir_all(&dir);
}
