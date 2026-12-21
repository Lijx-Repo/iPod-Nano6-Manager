use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use ipodkit::artwork::ArtworkDb;
use std::io::Cursor;

#[test]
fn bootstraps_first_cover_from_empty_artworkdb() {
    let root = std::env::temp_dir().join(format!("ipodkit-empty-artwork-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("ArtworkDB"), include_bytes!("fixtures/nano6_empty_artworkdb.bin")).unwrap();

    let mut art = ArtworkDb::parse(&std::fs::read(root.join("ArtworkDB")).unwrap()).unwrap();
    assert!(art.images().is_empty());
    let expected_id = art.next_id();

    let source = DynamicImage::ImageRgb8(RgbImage::from_pixel(4, 4, Rgb([30, 100, 200])));
    let mut encoded = Cursor::new(Vec::new());
    source.write_to(&mut encoded, ImageFormat::Png).unwrap();

    let id = art.add_image(&root, 42, encoded.get_ref()).unwrap();
    assert_eq!(id, expected_id);
    let reparsed = ArtworkDb::parse(&art.to_bytes()).unwrap();
    assert_eq!(reparsed.images().len(), 1);
    let formats = reparsed.formats().unwrap();
    assert_eq!(formats.len(), 4);
    for format in formats {
        assert_eq!(std::fs::metadata(root.join(&format.file)).unwrap().len(), format.image_size as u64);
    }

    let _ = std::fs::remove_dir_all(&root);
}
