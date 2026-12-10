//! Firma hashAB (iPod nano 6G/7G).
//!
//! El cálculo lo hace la implementación en C de DigiDNA/hashab (vendor/hashab).
//! Entrada: SHA1 de 20 bytes + UUID de 8 bytes (FireWireGUID) + 23 bytes "aleatorios".
//! Salida: 57 bytes = `03 00` + 23 bytes derivados del aleatorio + 32 bytes de cifrado,
//! mezclados al final con una permutación y una transformación byte a byte, ambas reversibles.
//!
//! Como esa mezcla es reversible, de una firma existente se pueden recuperar los 23 bytes
//! aleatorios y recalcularla entera: así se comprueba una firma hecha por iTunes.

use sha1::{Digest, Sha1};

pub const SIGNATURE_LEN: usize = 57;

/// Bytes "aleatorios" fijos que usa libgpod (cualquier valor produce una firma válida).
pub const LIBGPOD_RND: [u8; 23] = *b"ABCDEFGHIJKLMNOPQRSTUVW";

mod ffi {
    extern "C" {
        pub fn calcHashAB(target: *mut u8, sha1: *mut u8, uuid: *mut u8, rnd_bytes: *const u8);
        pub static FINAL_PERM: [u8; 220];
    }
}

/// Calcula la firma hashAB.
pub fn compute(sha1: &[u8; 20], uuid: &[u8; 8], rnd: &[u8; 23]) -> [u8; SIGNATURE_LEN] {
    let mut out = [0u8; SIGNATURE_LEN];
    let mut sha1 = *sha1;
    let mut uuid = *uuid;
    // SAFETY: buffers del tamaño exacto que espera calcHashAB; la función no guarda punteros.
    unsafe { ffi::calcHashAB(out.as_mut_ptr(), sha1.as_mut_ptr(), uuid.as_mut_ptr(), rnd.as_ptr()) };
    out
}

/// Transformación aplicada a cada byte aleatorio (calcHashAB.c, paso "target[i + 2] = 69 * …").
fn rnd_transform(x: u8) -> u8 {
    x.wrapping_mul(69).wrapping_add(118u8.wrapping_mul(x & 0x5D)).wrapping_add(17)
}

/// Transformación final aplicada a los 55 bytes tras la permutación.
fn final_transform(x: u8) -> u8 {
    let mut y = 93 ^ 13u8.wrapping_mul(x);
    if x % 2 == 1 {
        y ^= 0x80;
    }
    y
}

fn final_perm() -> [usize; 55] {
    // SAFETY: tabla constante de sólo lectura definida en vendor/hashab/src/data/FINAL_PERM.c.
    let raw = unsafe { &ffi::FINAL_PERM };
    std::array::from_fn(|i| u32::from_le_bytes(raw[i * 4..i * 4 + 4].try_into().unwrap()) as usize)
}

/// Recupera los posibles bytes aleatorios usados para generar `sig`.
/// Devuelve varios candidatos si la transformación de bytes aleatorios no es biyectiva.
pub fn recover_rnd(sig: &[u8; SIGNATURE_LEN]) -> Vec<[u8; 23]> {
    if sig[0] != 3 || sig[1] != 0 {
        return vec![];
    }
    // Deshacer la transformación final (biyectiva).
    let mut inv_final = [0u8; 256];
    for x in 0..=255u8 {
        inv_final[final_transform(x) as usize] = x;
    }
    let mut v: [u8; 55] = std::array::from_fn(|k| inv_final[sig[k + 2] as usize]);
    // Deshacer los intercambios en orden inverso.
    let perm = final_perm();
    for i in (0..55).rev() {
        v.swap(i, perm[i]);
    }
    // Preimágenes de cada byte aleatorio.
    let mut pre: Vec<Vec<u8>> = vec![vec![]; 256];
    for x in 0..=255u8 {
        pre[rnd_transform(x) as usize].push(x);
    }
    let options: Vec<&Vec<u8>> = (0..23).map(|i| &pre[v[i] as usize]).collect();
    if options.iter().any(|o| o.is_empty()) {
        return vec![];
    }
    // Producto cartesiano (limitado para no explotar si hubiera muchas colisiones).
    let mut out = vec![[0u8; 23]];
    for (i, opts) in options.iter().enumerate() {
        let mut next = Vec::with_capacity(out.len() * opts.len());
        for base in &out {
            for &b in opts.iter() {
                let mut c = *base;
                c[i] = b;
                next.push(c);
            }
        }
        out = next;
        if out.len() > 4096 {
            out.truncate(4096);
        }
    }
    out
}

/// Comprueba una firma existente recalculándola con los bytes aleatorios recuperados.
pub fn verify(sig: &[u8; SIGNATURE_LEN], sha1: &[u8; 20], uuid: &[u8; 8]) -> bool {
    recover_rnd(sig).iter().any(|rnd| compute(sha1, uuid, rnd) == *sig)
}

/// SHA1 que se firma en la cabecera de iTunesDB/iTunesCDB (según libgpod):
/// todo el archivo tal cual se escribe (en iTunesCDB, ya comprimido) con estos campos a cero:
/// db_id (0x18, 8), hash58 (0x58, 20), hash72 (0x72, 46) y hashAB (0xAB, 57).
pub fn itunesdb_sha1(file: &[u8]) -> Option<[u8; 20]> {
    if file.len() < 0xF4 || &file[..4] != b"mhbd" {
        return None;
    }
    let mut buf = file.to_vec();
    for (off, len) in [(0x18, 8), (0x58, 20), (0x72, 46), (0xAB, SIGNATURE_LEN)] {
        buf[off..off + len].fill(0);
    }
    Some(Sha1::digest(&buf).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transformacion_final_es_biyectiva() {
        let mut seen = [false; 256];
        for x in 0..=255u8 {
            assert!(!std::mem::replace(&mut seen[final_transform(x) as usize], true));
        }
    }

    #[test]
    fn firma_y_recupera_rnd() {
        let sha1 = [7u8; 20];
        let uuid = [1, 2, 3, 4, 5, 6, 7, 8];
        let sig = compute(&sha1, &uuid, &LIBGPOD_RND);
        assert!(recover_rnd(&sig).contains(&LIBGPOD_RND));
        assert!(verify(&sig, &sha1, &uuid));
        let mut otro = sha1;
        otro[0] ^= 1;
        assert!(!verify(&sig, &otro, &uuid));
    }
}
