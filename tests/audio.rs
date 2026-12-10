//! Lectura de un MP3 real (testdata/audio/sleep_away.mp3, no incluido en git).
//! Valores de referencia: los que guardó iTunes para esa canción en el iPod.

use ipodkit::audio::{AudioKind, TrackInfo};
use std::path::Path;

#[test]
fn lee_mp3_como_itunes() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/audio/sleep_away.mp3");
    if !p.exists() {
        return;
    }
    let t = TrackInfo::from_file(&p).unwrap();
    assert_eq!(t.kind, AudioKind::Mp3);
    assert_eq!(t.title, "Sleep Away");
    assert_eq!(t.artist.as_deref(), Some("Bob Acri"));
    assert_eq!(t.album.as_deref(), Some("Bob Acri"));
    assert_eq!(t.year, 2004);
    assert_eq!(t.track_number, 3);
    assert_eq!(t.bitrate_kbps, 192);
    assert_eq!(t.sample_rate, 44100);
    // iTunes: 200568 ms. Se admite una pequeña diferencia de cálculo.
    assert!((t.duration_ms as i64 - 200_568).abs() < 100, "duración {}", t.duration_ms);
}
