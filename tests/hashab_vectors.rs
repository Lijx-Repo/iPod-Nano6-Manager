//! Vectores de prueba de DigiDNA/hashab (vendor/hashab/test-data.json, 100 casos).
//! Se generaron con los bytes aleatorios fijos de libgpod ("ABCDEFGHIJKLMNOPQRSTUVW").

use ipodkit::hashab;

fn unhex<const N: usize>(s: &str) -> [u8; N] {
    assert_eq!(s.len(), N * 2, "longitud inesperada: {s}");
    std::array::from_fn(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap())
}

/// Extrae los valores de un campo `"clave": "hex"` en orden (JSON simple, sin dependencias).
fn field<'a>(json: &'a str, key: &str) -> Vec<&'a str> {
    let pat = format!("\"{key}\": \"");
    json.match_indices(&pat)
        .map(|(i, _)| {
            let start = i + pat.len();
            let end = start + json[start..].find('"').unwrap();
            &json[start..end]
        })
        .collect()
}

#[test]
fn vectores_oficiales() {
    let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/vendor/hashab/test-data.json")).unwrap();
    let (sha1s, uuids, targets) = (field(&json, "sha1"), field(&json, "uuid"), field(&json, "target"));
    assert_eq!(sha1s.len(), 100);
    assert_eq!(sha1s.len(), uuids.len());
    assert_eq!(sha1s.len(), targets.len());

    for ((s, u), t) in sha1s.iter().zip(&uuids).zip(&targets) {
        let (sha1, uuid, target) = (unhex::<20>(s), unhex::<8>(u), unhex::<57>(t));
        assert_eq!(hashab::compute(&sha1, &uuid, &hashab::LIBGPOD_RND), target, "sha1={s}");
        assert!(hashab::verify(&target, &sha1, &uuid));
    }
}
