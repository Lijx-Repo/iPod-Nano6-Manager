//! Leer portadas de canciones (Rust y C) sobre la base real (testdata/, no incluida en git).

use ipodkit::artwork::{rgb565_to_image, ArtworkDb};
use ipodkit::ffi::*;
use ipodkit::Ipod;
use std::ffi::CString;
use std::path::Path;
use std::ptr;

fn ipod() -> Option<Ipod> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    src.join("iPod_Control/Artwork/ArtworkDB").exists().then(|| Ipod::open(src).unwrap())
}

#[test]
fn portada_en_cada_tamano() {
    let Some(ipod) = ipod() else { return };
    let db = ipod.database().unwrap();
    let art = ArtworkDb::parse(&std::fs::read(ipod.artwork_dir().join("ArtworkDB")).unwrap()).unwrap();
    let mut formats = art.formats().unwrap();
    formats.sort_by_key(|f| f.width);
    let (small, big) = (formats.first().unwrap(), formats.last().unwrap());

    let t = db.tracks.iter().find(|t| t.artwork_id != 0).unwrap();
    // 0: el mayor.
    let c = ipod.track_artwork(t.dbid, 0).unwrap().unwrap();
    assert_eq!((c.image_id, c.width, c.height), (t.artwork_id, big.width, big.height));
    assert_eq!(c.rgb.len(), (c.width * c.height * 3) as usize);
    let (w, h, px) = art.read_image(&ipod.artwork_dir(), t.artwork_id, big.id).unwrap();
    assert_eq!(rgb565_to_image(w, h, &px).into_raw(), c.rgb);
    // Un tamaño pequeño elige el menor que llegue; uno enorme, el mayor.
    assert_eq!(ipod.track_artwork(t.dbid, 1).unwrap().unwrap().width, small.width);
    assert_eq!(ipod.track_artwork(t.dbid, small.width + 1).unwrap().unwrap().width, formats[1].width);
    assert_eq!(ipod.track_artwork(t.dbid, 100_000).unwrap().unwrap().width, big.width);
    // PNG decodificable con el mismo contenido.
    let png = image::load_from_memory(&c.to_png().unwrap()).unwrap().to_rgb8();
    assert_eq!((png.width(), png.height()), (c.width, c.height));
    assert_eq!(png.into_raw(), c.rgb);
    // Todas las canciones con portada la tienen legible.
    for t in db.tracks.iter().filter(|t| t.artwork_id != 0) {
        assert!(ipod.track_artwork(t.dbid, 0).unwrap().is_some());
    }
    // Sin portada y canción inexistente.
    if let Some(t) = db.tracks.iter().find(|t| t.artwork_id == 0) {
        assert!(ipod.track_artwork(t.dbid, 0).unwrap().is_none());
    }
    assert!(matches!(ipod.track_artwork(1, 0), Err(ipodkit::Error::NotFound(_))));
}

#[test]
fn portada_desde_c() {
    let Some(ipod) = ipod() else { return };
    let db = ipod.database().unwrap();
    let t = db.tracks.iter().find(|t| t.artwork_id != 0).unwrap();
    let expected = ipod.track_artwork(t.dbid, 0).unwrap().unwrap();
    unsafe {
        let mut h = ptr::null_mut();
        let root = CString::new(ipod.root.to_str().unwrap()).unwrap();
        assert_eq!(ipodkit_open(root.as_ptr(), &mut h), IPODKIT_OK);

        let mut list = ptr::null_mut();
        assert_eq!(ipodkit_list_tracks(h, &mut list), IPODKIT_OK);
        let i = db.tracks.iter().position(|x| x.dbid == t.dbid).unwrap();
        let mut ct = std::mem::zeroed::<IpodkitTrack>();
        assert_eq!(ipodkit_tracks_get(list, i, &mut ct), IPODKIT_OK);
        assert_eq!(ct.artwork_id, t.artwork_id);
        ipodkit_tracks_free(list);

        let mut img = ptr::null_mut();
        assert_eq!(ipodkit_track_artwork(h, t.dbid, 0, &mut img), IPODKIT_OK);
        assert!(!img.is_null());
        let (mut w, mut hh, mut n) = (0, 0, 0usize);
        ipodkit_image_size(img, &mut w, &mut hh);
        assert_eq!((w, hh), (expected.width, expected.height));
        let px = ipodkit_image_rgb(img, &mut n);
        assert_eq!(std::slice::from_raw_parts(px, n), &expected.rgb[..]);
        let (mut data, mut len) = (ptr::null_mut(), 0usize);
        assert_eq!(ipodkit_image_png(img, &mut data, &mut len), IPODKIT_OK);
        assert_eq!(std::slice::from_raw_parts(data, len), &expected.to_png().unwrap()[..]);
        ipodkit_bytes_free(data, len);
        ipodkit_image_free(img);

        if let Some(none) = db.tracks.iter().find(|t| t.artwork_id == 0) {
            let mut img = 1usize as *mut IpodkitImage;
            assert_eq!(ipodkit_track_artwork(h, none.dbid, 0, &mut img), IPODKIT_OK);
            assert!(img.is_null());
        }
        assert_eq!(ipodkit_track_artwork(h, 1, 0, &mut ptr::null_mut()), IPODKIT_ERR_NOT_FOUND);
        ipodkit_close(h);
    }
}
