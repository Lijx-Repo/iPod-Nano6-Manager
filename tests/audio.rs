//! Reading a real MP3 (testdata/audio/sleep_away.mp3, not in git).
//! Reference values: the ones iTunes stored for that track on the iPod.

use ipodkit::audio::{AudioKind, TrackInfo};
use std::path::Path;

#[test]
fn reads_mp3_like_itunes() {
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
    // iTunes: 200568 ms. A small calculation difference is allowed.
    assert!((t.duration_ms as i64 - 200_568).abs() < 100, "duration {}", t.duration_ms);
}
