//! Tests against a real copy of an iPod nano 6G in `testdata/nano6g`.
//! That folder is not pushed to the repository (personal data); if it does not exist, the tests are skipped.

use ipodkit::sysinfo::ChecksumKind;
use ipodkit::Ipod;
use std::path::Path;

fn fixture() -> Option<Ipod> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !p.exists() {
        eprintln!("testdata/nano6g does not exist: test skipped");
        return None;
    }
    Some(Ipod::open(p).unwrap())
}

#[test]
fn sysinfo_identifies_nano6g() {
    let Some(ipod) = fixture() else { return };
    let si = ipod.sysinfo().unwrap();
    assert_eq!(si.model_name(), "iPod nano (6th generation)");
    assert_eq!(si.checksum_kind(), ChecksumKind::HashAB);
    assert_eq!(si.firewire_guid.as_ref().map(Vec::len), Some(8));
}

#[test]
fn itunescdb_matches_sqlite() {
    let Some(ipod) = fixture() else { return };
    let db = ipod.database().unwrap();
    assert!(db.compressed);

    let sqlite = ipod.sqlite_dbs().unwrap();
    let rows = |db: &str, t: &str| {
        sqlite
            .iter()
            .find(|s| s.path.file_name().unwrap() == db)
            .and_then(|s| s.table(t))
            .map(|t| t.rows as usize)
            .unwrap()
    };
    assert_eq!(db.tracks.len(), rows("Library.itdb", "item"));
    assert_eq!(db.tracks.len(), rows("Locations.itdb", "location"));
    assert_eq!(db.artists.len(), rows("Library.itdb", "artist"));

    for t in &db.tracks {
        assert!(t.title().is_some(), "track {} has no title", t.id);
        assert!(t.ipod_path().is_some_and(|p| p.starts_with(":iPod_Control:Music:")));
    }
}

#[test]
fn itunes_hashab_signatures_are_valid() {
    let Some(ipod) = fixture() else { return };
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok, "Locations.itdb.cbk signature");
    assert!(v.itunesdb_ok, "iTunesCDB header signature");
}

#[test]
fn itunescdb_signature_fails_if_tampered() {
    use ipodkit::hashab;
    let Some(ipod) = fixture() else { return };
    let uuid = ipod.hashab_uuid().unwrap();
    let mut file = std::fs::read(ipod.itunesdb_path().unwrap()).unwrap();
    let sig: [u8; 57] = file[0xAB..0xAB + 57].try_into().unwrap();

    // iTunes uses truly random bytes (not libgpod's fixed ones).
    let rnd = hashab::recover_rnd(&sig);
    assert!(!rnd.is_empty());
    assert!(!rnd.contains(&hashab::LIBGPOD_RND));

    assert!(hashab::verify(&sig, &hashab::itunesdb_sha1(&file).unwrap(), &uuid));
    let last = file.len() - 1;
    file[last] ^= 1;
    assert!(!hashab::verify(&sig, &hashab::itunesdb_sha1(&file).unwrap(), &uuid));

    // The fields that are zeroed do not affect the signature.
    file[last] ^= 1;
    file[0x18] ^= 0xFF; // db_id
    assert!(hashab::verify(&sig, &hashab::itunesdb_sha1(&file).unwrap(), &uuid));
}

#[test]
fn cbk_sha1s_are_correct() {
    let Some(ipod) = fixture() else { return };
    let (_, check) = ipod.check_locations_cbk().unwrap();
    assert!(check.sha1_parts_ok(), "{check:?}");
}
