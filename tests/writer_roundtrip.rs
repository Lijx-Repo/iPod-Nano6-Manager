//! Ida y vuelta con la base real de iTunes (testdata/nano6g, no incluida en git).
//! Se lee, se vuelve a escribir sin cambios y se compara con el original.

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
fn cuerpo_itunescdb_identico() {
    let Some(ipod) = fixture() else { return };
    let file = std::fs::read(ipod.itunesdb_path().unwrap()).unwrap();
    let db = DbFile::parse(&file).unwrap();
    assert!(db.compressed);
    assert_eq!(db.body_bytes(), original_body(&file), "el cuerpo reescrito difiere del de iTunes");
}

#[test]
fn itunescdb_reescrito_valido() {
    let Some(ipod) = fixture() else { return };
    let uuid = ipod.hashab_uuid().unwrap();
    let file = std::fs::read(ipod.itunesdb_path().unwrap()).unwrap();
    let db = DbFile::parse(&file).unwrap();

    let out = db.to_file(Some(HashAbKey { uuid: &uuid, rnd: &hashab::LIBGPOD_RND })).unwrap();

    // La cabecera sólo cambia en el tamaño total (0x08) y en la firma (0xAB..0xE4).
    let hlen = db.header.len();
    for i in 0..hlen {
        if (0x08..0x0C).contains(&i) || (0xAB..0xAB + 57).contains(&i) {
            continue;
        }
        assert_eq!(out[i], file[i], "byte de cabecera {i:#x} distinto");
    }
    assert_eq!(u32::from_le_bytes(out[8..12].try_into().unwrap()) as usize, out.len());

    // Se vuelve a leer igual, y la firma es válida.
    let again = DbFile::parse(&out).unwrap();
    assert!(again.datasets == db.datasets, "el contenido releído no coincide");
    let sig: [u8; 57] = out[0xAB..0xAB + 57].try_into().unwrap();
    assert!(hashab::verify(&sig, &hashab::itunesdb_sha1(&out).unwrap(), &uuid));

    // Y el lector de alto nivel ve lo mismo.
    let a = ipodkit::itunesdb::Database::from_bytes(&file).unwrap();
    let b = ipodkit::itunesdb::Database::from_bytes(&out).unwrap();
    assert_eq!(a.tracks.len(), b.tracks.len());
    assert!(a.tracks.iter().zip(&b.tracks).all(|(x, y)| x.strings == y.strings && x.dbid == y.dbid));
}

#[test]
fn itunescdb_con_rnd_de_itunes_da_la_misma_firma() {
    // Con los mismos bytes aleatorios que usó iTunes y el mismo contenido comprimido,
    // la firma calculada debe ser idéntica a la original.
    let Some(ipod) = fixture() else { return };
    let uuid = ipod.hashab_uuid().unwrap();
    let file = std::fs::read(ipod.itunesdb_path().unwrap()).unwrap();
    let sig: [u8; 57] = file[0xAB..0xAB + 57].try_into().unwrap();
    let rnd = hashab::recover_rnd(&sig);
    let sha1 = hashab::itunesdb_sha1(&file).unwrap();
    assert!(rnd.iter().any(|r| hashab::compute(&sha1, &uuid, r) == sig));
}

#[test]
fn rewrite_copy_produce_copia_valida_y_no_pisa() {
    let Some(ipod) = fixture() else { return };
    let dst = std::env::temp_dir().join(format!("ipodkit-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);

    let copy = ipod.rewrite_copy(&dst, &hashab::LIBGPOD_RND).unwrap();
    let v = copy.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok);
    assert_eq!(copy.database().unwrap().tracks.len(), ipod.database().unwrap().tracks.len());

    // Una segunda vez sobre la misma carpeta (ya no vacía) se rechaza.
    assert!(ipod.rewrite_copy(&dst, &hashab::LIBGPOD_RND).is_err());
    std::fs::remove_dir_all(&dst).unwrap();
}

#[test]
fn cbk_regenerado_identico() {
    let Some(ipod) = fixture() else { return };
    let uuid = ipod.hashab_uuid().unwrap();
    let dir = ipod.itlp_dir();
    let orig = std::fs::read(dir.join("Locations.itdb.cbk")).unwrap();
    let loc = std::fs::read(dir.join("Locations.itdb")).unwrap();

    let sig: [u8; 57] = orig[..57].try_into().unwrap();
    let rnd = hashab::recover_rnd(&sig);
    assert!(
        rnd.iter().any(|r| cbk::build_hashab(&loc, &uuid, r) == orig),
        "el .cbk regenerado con el aleatorio de iTunes no es idéntico al original"
    );
}
