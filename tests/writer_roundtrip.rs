//! Round trip with the real iTunes database (testdata/nano6g, not included in git).
//! It is read, written back unchanged and compared with the original.

use flate2::read::ZlibDecoder;
use ipodkit::writer::{DbFile, HashAbKey};
use ipodkit::{cbk, hashab, Ipod};
use std::io::Read;
use std::path::Path;

fn fixture() -> Option<Ipod> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    p.exists().then(|| Ipod::open(p).unwrap())
}

fn original_body(file: &[u8]) -> Vec<u8> {
    let hlen = u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize;
    let mut out = Vec::new();
    ZlibDecoder::new(&file[hlen..]).read_to_end(&mut out).unwrap();
    out
}

#[test]
fn itunescdb_body_is_identical() {
    let Some(ipod) = fixture() else { return };
    let file = std::fs::read(ipod.itunesdb_path().unwrap()).unwrap();
    let db = DbFile::parse(&file).unwrap();
    assert!(db.compressed);
    assert_eq!(db.body_bytes(), original_body(&file), "the rewritten body differs from the iTunes one");
}

#[test]
fn rewritten_itunescdb_is_valid() {
    let Some(ipod) = fixture() else { return };
    let uuid = ipod.hashab_uuid().unwrap();
    let file = std::fs::read(ipod.itunesdb_path().unwrap()).unwrap();
    let db = DbFile::parse(&file).unwrap();

    let out = db.to_file(Some(HashAbKey { uuid: &uuid, rnd: &hashab::LIBGPOD_RND })).unwrap();

    // The header only changes in the total size (0x08) and the signature (0xAB..0xE4).
    let hlen = db.header.len();
    for i in 0..hlen {
        if (0x08..0x0C).contains(&i) || (0xAB..0xAB + 57).contains(&i) {
            continue;
        }
        assert_eq!(out[i], file[i], "header byte {i:#x} differs");
    }
    assert_eq!(u32::from_le_bytes(out[8..12].try_into().unwrap()) as usize, out.len());

    // It reads back the same, and the signature is valid.
    let again = DbFile::parse(&out).unwrap();
    assert!(again.datasets == db.datasets, "the re-read content does not match");
    let sig: [u8; 57] = out[0xAB..0xAB + 57].try_into().unwrap();
    assert!(hashab::verify(&sig, &hashab::itunesdb_sha1(&out).unwrap(), &uuid));

    // And the high-level reader sees the same.
    let a = ipodkit::itunesdb::Database::from_bytes(&file).unwrap();
    let b = ipodkit::itunesdb::Database::from_bytes(&out).unwrap();
    assert_eq!(a.tracks.len(), b.tracks.len());
    assert!(a.tracks.iter().zip(&b.tracks).all(|(x, y)| x.strings == y.strings && x.dbid == y.dbid));
}

#[test]
fn itunescdb_with_itunes_rnd_gives_same_signature() {
    // With the same random bytes iTunes used and the same compressed content,
    // the computed signature must be identical to the original.
    let Some(ipod) = fixture() else { return };
    let uuid = ipod.hashab_uuid().unwrap();
    let file = std::fs::read(ipod.itunesdb_path().unwrap()).unwrap();
    let sig: [u8; 57] = file[0xAB..0xAB + 57].try_into().unwrap();
    let rnd = hashab::recover_rnd(&sig);
    let sha1 = hashab::itunesdb_sha1(&file).unwrap();
    assert!(rnd.iter().any(|r| hashab::compute(&sha1, &uuid, r) == sig));
}

#[test]
fn rewrite_copy_makes_valid_copy_and_does_not_overwrite() {
    let Some(ipod) = fixture() else { return };
    let dst = std::env::temp_dir().join(format!("ipodkit-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);

    let copy = ipod.rewrite_copy(&dst, &hashab::LIBGPOD_RND).unwrap();
    let v = copy.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok);
    assert_eq!(copy.database().unwrap().tracks.len(), ipod.database().unwrap().tracks.len());

    // A second time on the same (no longer empty) folder is rejected.
    assert!(ipod.rewrite_copy(&dst, &hashab::LIBGPOD_RND).is_err());
    std::fs::remove_dir_all(&dst).unwrap();
}

#[test]
fn regenerated_cbk_is_identical() {
    let Some(ipod) = fixture() else { return };
    let uuid = ipod.hashab_uuid().unwrap();
    let dir = ipod.itlp_dir();
    let orig = std::fs::read(dir.join("Locations.itdb.cbk")).unwrap();
    let loc = std::fs::read(dir.join("Locations.itdb")).unwrap();

    let sig: [u8; 57] = orig[..57].try_into().unwrap();
    let rnd = hashab::recover_rnd(&sig);
    assert!(
        rnd.iter().any(|r| cbk::build_hashab(&loc, &uuid, r) == orig),
        "the .cbk regenerated with the iTunes random bytes is not identical to the original"
    );
}
