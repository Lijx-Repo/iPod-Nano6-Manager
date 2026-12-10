//! Escritura de iTunesDB / iTunesCDB a partir del árbol de bloques.
//!
//! Orden (igual que libgpod): serializar → comprimir (iTunesCDB) → firmar la cabecera.

use crate::hashab;
use crate::itunesdb::MHBD_HASHAB_OFFSET;
use crate::tree::Chunk;
use crate::{fmt_err, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::{Read, Write};

/// Archivo de base de datos: cabecera mhbd (cruda) + conjuntos mhsd.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbFile {
    pub header: Vec<u8>,
    pub datasets: Vec<Chunk>,
    /// true para iTunesCDB (cuerpo comprimido con zlib).
    pub compressed: bool,
}

/// Datos para firmar con hashAB.
pub struct HashAbKey<'a> {
    pub uuid: &'a [u8; 8],
    pub rnd: &'a [u8; 23],
}

impl DbFile {
    pub fn parse(file: &[u8]) -> Result<Self> {
        if file.len() < 12 || &file[..4] != b"mhbd" {
            return fmt_err("no empieza por 'mhbd'");
        }
        let header_len = u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize;
        if file.len() < header_len {
            return fmt_err("cabecera mhbd truncada");
        }
        let header = file[..header_len].to_vec();
        let rest = &file[header_len..];
        let compressed = rest.len() >= 4 && &rest[..4] != b"mhsd";
        let body = if compressed {
            let mut out = Vec::new();
            ZlibDecoder::new(rest).read_to_end(&mut out)?;
            out
        } else {
            rest.to_vec()
        };
        let datasets = Chunk::parse_all(&body)?;
        if let Some(c) = datasets.iter().find(|c| &c.tag != b"mhsd") {
            return fmt_err(format!("se esperaba mhsd y hay '{}'", c.tag_str()));
        }
        Ok(Self { header, datasets, compressed })
    }

    /// Cuerpo sin comprimir (los mhsd seguidos).
    pub fn body_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for d in &self.datasets {
            d.write(&mut out);
        }
        out
    }

    /// Genera el archivo completo. Si `key` es `Some`, firma la cabecera con hashAB.
    pub fn to_file(&self, key: Option<HashAbKey>) -> Result<Vec<u8>> {
        let body = self.body_bytes();
        let payload = if self.compressed {
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
            enc.write_all(&body)?;
            enc.finish()?
        } else {
            body
        };

        let mut file = self.header.clone();
        let hlen = file.len();
        let set = |f: &mut Vec<u8>, off: usize, v: u32| {
            if off + 4 <= hlen {
                f[off..off + 4].copy_from_slice(&v.to_le_bytes());
            }
        };
        set(&mut file, 0x14, self.datasets.len() as u32);
        // En iTunesCDB el tamaño total es el del archivo ya comprimido.
        set(&mut file, 0x08, (hlen + payload.len()) as u32);
        file.extend_from_slice(&payload);

        if let Some(k) = key {
            if hlen < MHBD_HASHAB_OFFSET + hashab::SIGNATURE_LEN {
                return fmt_err("la cabecera mhbd es demasiado corta para hashAB");
            }
            file[MHBD_HASHAB_OFFSET..MHBD_HASHAB_OFFSET + hashab::SIGNATURE_LEN].fill(0);
            let sha1 = hashab::itunesdb_sha1(&file).expect("cabecera mhbd válida");
            let sig = hashab::compute(&sha1, k.uuid, k.rnd);
            file[MHBD_HASHAB_OFFSET..MHBD_HASHAB_OFFSET + hashab::SIGNATURE_LEN].copy_from_slice(&sig);
        }
        Ok(file)
    }
}
