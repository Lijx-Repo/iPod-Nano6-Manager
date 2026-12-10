//! Pruebas contra una copia real de un iPod nano 6G en `testdata/nano6g`.
//! Esa carpeta no se sube al repositorio (datos personales); si no existe, las pruebas se saltan.

use ipodkit::sysinfo::ChecksumKind;
use ipodkit::Ipod;
use std::path::Path;

fn fixture() -> Option<Ipod> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !p.exists() {
        eprintln!("testdata/nano6g no existe: prueba omitida");
        return None;
    }
    Some(Ipod::open(p).unwrap())
}

#[test]
fn sysinfo_identifica_nano6g() {
    let Some(ipod) = fixture() else { return };
    let si = ipod.sysinfo().unwrap();
    assert_eq!(si.model_name(), "iPod nano (6ª generación)");
    assert_eq!(si.checksum_kind(), ChecksumKind::HashAB);
    assert_eq!(si.firewire_guid.as_ref().map(Vec::len), Some(8));
}

#[test]
fn itunescdb_coincide_con_sqlite() {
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
        assert!(t.title().is_some(), "canción {} sin título", t.id);
        assert!(t.ipod_path().is_some_and(|p| p.starts_with(":iPod_Control:Music:")));
    }
}

#[test]
fn firmas_hashab_de_itunes_validas() {
    let Some(ipod) = fixture() else { return };
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok, "firma de Locations.itdb.cbk");
    assert!(v.itunesdb_ok, "firma de la cabecera de iTunesCDB");
}

#[test]
fn firma_itunescdb_falla_si_se_altera() {
    use ipodkit::hashab;
    let Some(ipod) = fixture() else { return };
    let uuid = ipod.hashab_uuid().unwrap();
    let mut file = std::fs::read(ipod.itunesdb_path().unwrap()).unwrap();
    let sig: [u8; 57] = file[0xAB..0xAB + 57].try_into().unwrap();

    // iTunes usa bytes aleatorios de verdad (no los fijos de libgpod).
    let rnd = hashab::recover_rnd(&sig);
    assert!(!rnd.is_empty());
    assert!(!rnd.contains(&hashab::LIBGPOD_RND));

    assert!(hashab::verify(&sig, &hashab::itunesdb_sha1(&file).unwrap(), &uuid));
    let last = file.len() - 1;
    file[last] ^= 1;
    assert!(!hashab::verify(&sig, &hashab::itunesdb_sha1(&file).unwrap(), &uuid));

    // Los campos que se ponen a cero no afectan a la firma.
    file[last] ^= 1;
    file[0x18] ^= 0xFF; // db_id
    assert!(hashab::verify(&sig, &hashab::itunesdb_sha1(&file).unwrap(), &uuid));
}

#[test]
fn cbk_sha1_correctos() {
    let Some(ipod) = fixture() else { return };
    let (_, check) = ipod.check_locations_cbk().unwrap();
    assert!(check.sha1_parts_ok(), "{check:?}");
}
