//! Lector de `iTunesDB` / `iTunesCDB`.
//!
//! Estructura (todo little-endian), cada bloque empieza por una etiqueta de 4 letras:
//! ```text
//! mhbd                       cabecera de la base de datos
//! └─ mhsd (tipo N)           conjunto de datos
//!    ├─ mhlt → mhit*         canciones  (cada mhit lleva mhod* con textos)
//!    ├─ mhlp → mhyp*         listas     (cada mhyp lleva mhod* y mhip*)
//!    ├─ mhla → mhia*         álbumes
//!    └─ mhli → mhii*         artistas
//! ```
//! En `iTunesCDB` todo lo que va tras la cabecera mhbd está comprimido con zlib.

use crate::bytes::{tag_str, Reader};
use crate::{fmt_err, Result};
use flate2::read::ZlibDecoder;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

/// Segundos entre 1904-01-01 (época de Mac) y 1970-01-01.
pub const MAC_EPOCH_OFFSET: i64 = 2_082_844_800;

/// Offset y tamaño del hashAB dentro de la cabecera mhbd.
pub const MHBD_HASHAB_OFFSET: usize = 0xAB;
pub const HASHAB_LEN: usize = 57;

#[derive(Debug, Clone)]
pub struct Database {
    pub header: DbHeader,
    /// true si venía de un iTunesCDB (cuerpo comprimido).
    pub compressed: bool,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    /// Listas especiales de podcasts (mhsd tipo 3).
    pub podcast_playlists: Vec<Playlist>,
    pub smart_playlists: Vec<Playlist>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    /// Tipos de mhsd presentes y su tamaño, incluidos los que no se interpretan.
    pub datasets: Vec<(u32, usize)>,
}

#[derive(Debug, Clone)]
pub struct DbHeader {
    pub header_len: u32,
    pub total_len: u32,
    pub version: u32,
    pub num_children: u32,
    pub db_id: u64,
    pub platform: u16,
    pub language: String,
    pub persistent_id: u64,
    /// Bytes de la firma hashAB (si la cabecera es lo bastante larga).
    pub hash_ab: Option<Vec<u8>>,
    /// Cabecera mhbd completa, sin interpretar.
    pub raw: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct Track {
    pub id: u32,
    pub dbid: u64,
    pub filetype: String,
    pub size: u32,
    pub length_ms: u32,
    pub track_nr: u32,
    pub total_tracks: u32,
    pub disc_nr: u32,
    pub total_discs: u32,
    pub year: u32,
    pub bitrate: u32,
    pub samplerate: u32,
    pub rating: u8,
    pub play_count: u32,
    pub time_added: u32,
    pub time_modified: u32,
    pub last_played: u32,
    pub media_type: u32,
    /// Id de la imagen de portada en ArtworkDB (0 = sin portada).
    pub artwork_id: u32,
    /// Textos por tipo de mhod (1 título, 2 ruta, 3 álbum, 4 artista, 5 género…).
    pub strings: BTreeMap<u32, String>,
}

impl Track {
    /// Música, audiolibro o podcast (`None` si es otro tipo, p. ej. vídeo).
    pub fn media_kind(&self) -> Option<crate::audio::MediaKind> {
        crate::audio::MediaKind::from_code(self.media_type)
    }
    pub fn title(&self) -> Option<&str> {
        self.strings.get(&mhod::TITLE).map(String::as_str)
    }
    pub fn artist(&self) -> Option<&str> {
        self.strings.get(&mhod::ARTIST).map(String::as_str)
    }
    pub fn album(&self) -> Option<&str> {
        self.strings.get(&mhod::ALBUM).map(String::as_str)
    }
    pub fn genre(&self) -> Option<&str> {
        self.strings.get(&mhod::GENRE).map(String::as_str)
    }
    /// Ruta en formato iPod, p. ej. `:iPod_Control:Music:F00:ABCD.mp3`.
    pub fn ipod_path(&self) -> Option<&str> {
        self.strings.get(&mhod::LOCATION).map(String::as_str)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Playlist {
    pub id: u64,
    pub is_master: bool,
    pub name: Option<String>,
    pub track_ids: Vec<u32>,
    /// true si es una lista inteligente (lleva mhod 50/51).
    pub is_smart: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Album {
    pub id: u32,
    pub strings: BTreeMap<u32, String>,
}

#[derive(Debug, Clone, Default)]
pub struct Artist {
    pub id: u32,
    pub strings: BTreeMap<u32, String>,
}

/// Tipos de mhod conocidos.
pub mod mhod {
    pub const TITLE: u32 = 1;
    pub const LOCATION: u32 = 2;
    pub const ALBUM: u32 = 3;
    pub const ARTIST: u32 = 4;
    pub const GENRE: u32 = 5;
    pub const FILETYPE: u32 = 6;
    pub const COMMENT: u32 = 8;
    pub const COMPOSER: u32 = 12;
    pub const ALBUM_ARTIST: u32 = 22;
    pub const SMART_PREFS: u32 = 50;
    pub const SMART_RULES: u32 = 51;
    pub const ALBUM_NAME: u32 = 200;
    pub const ALBUM_ARTIST_NAME: u32 = 201;
    pub const ARTIST_NAME: u32 = 300;
}

impl Database {
    pub fn from_file(path: &Path) -> Result<Self> {
        Self::from_bytes(&std::fs::read(path)?)
    }

    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        let r = Reader::new(data);
        if &r.tag(0)? != b"mhbd" {
            return fmt_err("no empieza por 'mhbd'");
        }
        let header_len = r.u32(4)? as usize;
        let total_len = r.u32(8)?;
        let hdr = r.slice(0, header_len)?;
        let h = Reader::new(hdr);

        let header = DbHeader {
            header_len: header_len as u32,
            total_len,
            version: h.u32_if(0x10, header_len)?,
            num_children: h.u32_if(0x14, header_len)?,
            db_id: h.u64_if(0x18, header_len)?,
            platform: if 0x22 <= header_len { h.u16(0x20)? } else { 0 },
            language: if 0x48 <= header_len {
                String::from_utf8_lossy(h.slice(0x46, 2)?).into_owned()
            } else {
                String::new()
            },
            persistent_id: h.u64_if(0x48, header_len)?,
            hash_ab: if MHBD_HASHAB_OFFSET + HASHAB_LEN <= header_len {
                Some(h.slice(MHBD_HASHAB_OFFSET, HASHAB_LEN)?.to_vec())
            } else {
                None
            },
            raw: hdr.to_vec(),
        };

        // Cuerpo: comprimido con zlib (iTunesCDB) o en claro (iTunesDB).
        let rest = &data[header_len..];
        let (body, compressed) = if rest.len() >= 2 && rest[0] == 0x78 && &rest[..4] != b"mhsd" {
            let mut out = Vec::new();
            ZlibDecoder::new(rest).read_to_end(&mut out)?;
            (out, true)
        } else {
            (rest.to_vec(), false)
        };

        let mut db = Database {
            header,
            compressed,
            tracks: vec![],
            playlists: vec![],
            podcast_playlists: vec![],
            smart_playlists: vec![],
            albums: vec![],
            artists: vec![],
            datasets: vec![],
        };

        let b = Reader::new(&body);
        let mut off = 0usize;
        for _ in 0..db.header.num_children {
            if off >= body.len() {
                break;
            }
            if &b.tag(off)? != b"mhsd" {
                return fmt_err(format!("se esperaba mhsd en {off:#x}, hay '{}'", tag_str(&b.tag(off)?)));
            }
            let sd_hlen = b.u32(off + 4)? as usize;
            let sd_total = b.u32(off + 8)? as usize;
            let sd_type = b.u32(off + 12)?;
            if sd_total < sd_hlen {
                return fmt_err(format!("mhsd en {off:#x} con tamaño {sd_total} menor que su cabecera"));
            }
            let content = b.slice(off + sd_hlen, sd_total - sd_hlen)?;
            db.datasets.push((sd_type, sd_total));
            db.parse_dataset(sd_type, content)?;
            off += sd_total;
        }
        Ok(db)
    }

    fn parse_dataset(&mut self, sd_type: u32, content: &[u8]) -> Result<()> {
        let r = Reader::new(content);
        if content.len() < 12 {
            return Ok(());
        }
        let list_tag = r.tag(0)?;
        let list_hlen = r.u32(4)? as usize;
        let count = r.u32(8)? as usize;
        let mut off = list_hlen;
        let mut items: Vec<&[u8]> = Vec::with_capacity(count);
        for _ in 0..count {
            let total = r.u32(off + 8)? as usize;
            items.push(r.slice(off, total)?);
            off += total;
        }
        match (&list_tag, sd_type) {
            (b"mhlt", _) => {
                for it in items {
                    self.tracks.push(parse_mhit(it)?);
                }
            }
            (b"mhlp", t) => {
                for it in items {
                    let pl = parse_mhyp(it)?;
                    match t {
                        2 => self.playlists.push(pl),
                        3 => self.podcast_playlists.push(pl),
                        _ => self.smart_playlists.push(pl),
                    }
                }
            }
            (b"mhla", _) => {
                for it in items {
                    let ir = Reader::new(it);
                    let hlen = ir.u32(4)? as usize;
                    let n = ir.u32(12)? as usize;
                    self.albums.push(Album {
                        id: ir.u32_if(0x10, hlen)?,
                        strings: parse_mhods(it, hlen, n)?,
                    });
                }
            }
            (b"mhli", _) => {
                for it in items {
                    let ir = Reader::new(it);
                    let hlen = ir.u32(4)? as usize;
                    let n = ir.u32(12)? as usize;
                    self.artists.push(Artist {
                        id: ir.u32_if(0x10, hlen)?,
                        strings: parse_mhods(it, hlen, n)?,
                    });
                }
            }
            _ => {} // tipos aún no interpretados: quedan registrados en `datasets`
        }
        Ok(())
    }
}

fn parse_mhit(it: &[u8]) -> Result<Track> {
    let r = Reader::new(it);
    if &r.tag(0)? != b"mhit" {
        return fmt_err(format!("se esperaba mhit, hay '{}'", tag_str(&r.tag(0)?)));
    }
    let h = r.u32(4)? as usize;
    let n_mhods = r.u32(0x0C)? as usize;
    let ft = r.u32_if(0x18, h)?.to_be_bytes();
    Ok(Track {
        id: r.u32_if(0x10, h)?,
        filetype: String::from_utf8_lossy(&ft).trim().to_owned(),
        rating: r.u8_if(0x1F, h)?,
        time_modified: r.u32_if(0x20, h)?,
        size: r.u32_if(0x24, h)?,
        length_ms: r.u32_if(0x28, h)?,
        track_nr: r.u32_if(0x2C, h)?,
        total_tracks: r.u32_if(0x30, h)?,
        year: r.u32_if(0x34, h)?,
        bitrate: r.u32_if(0x38, h)?,
        samplerate: r.u32_if(0x3C, h)? >> 16,
        play_count: r.u32_if(0x50, h)?,
        last_played: r.u32_if(0x58, h)?,
        disc_nr: r.u32_if(0x5C, h)?,
        total_discs: r.u32_if(0x60, h)?,
        time_added: r.u32_if(0x68, h)?,
        dbid: r.u64_if(0x70, h)?,
        media_type: r.u32_if(0xD0, h)?,
        artwork_id: r.u32_if(0x160, h)?,
        strings: parse_mhods(it, h, n_mhods)?,
    })
}

fn parse_mhyp(it: &[u8]) -> Result<Playlist> {
    let r = Reader::new(it);
    if &r.tag(0)? != b"mhyp" {
        return fmt_err(format!("se esperaba mhyp, hay '{}'", tag_str(&r.tag(0)?)));
    }
    let h = r.u32(4)? as usize;
    let total = r.u32(8)? as usize;
    let mut pl = Playlist {
        is_master: r.u8_if(0x14, h)? != 0,
        id: r.u64_if(0x1C, h)?,
        ..Default::default()
    };
    let mut off = h;
    while off + 12 <= total {
        let tag = r.tag(off)?;
        let clen = r.u32(off + 8)? as usize;
        if clen == 0 {
            return fmt_err(format!("bloque '{}' de tamaño 0", tag_str(&tag)));
        }
        let chunk = r.slice(off, clen)?;
        match &tag {
            b"mhod" => {
                let t = r.u32(off + 12)?;
                if t == mhod::TITLE {
                    pl.name = mhod_string(chunk)?;
                } else if t == mhod::SMART_PREFS || t == mhod::SMART_RULES {
                    pl.is_smart = true;
                }
            }
            b"mhip" => {
                let cr = Reader::new(chunk);
                let ch = cr.u32(4)? as usize;
                pl.track_ids.push(cr.u32_if(0x18, ch)?);
            }
            _ => {}
        }
        off += clen;
    }
    Ok(pl)
}

/// Lee `count` mhods que empiezan en `start` y devuelve los de texto.
fn parse_mhods(it: &[u8], start: usize, count: usize) -> Result<BTreeMap<u32, String>> {
    let r = Reader::new(it);
    let mut out = BTreeMap::new();
    let mut off = start;
    for _ in 0..count {
        if &r.tag(off)? != b"mhod" {
            return fmt_err(format!("se esperaba mhod en {off:#x}, hay '{}'", tag_str(&r.tag(off)?)));
        }
        let total = r.u32(off + 8)? as usize;
        let t = r.u32(off + 12)?;
        if let Some(s) = mhod_string(r.slice(off, total)?)? {
            out.insert(t, s);
        }
        off += total;
    }
    Ok(out)
}

/// Devuelve el texto de un mhod, o None si ese tipo no es de texto.
fn mhod_string(m: &[u8]) -> Result<Option<String>> {
    let r = Reader::new(m);
    let h = r.u32(4)? as usize;
    let total = r.u32(8)? as usize;
    let t = r.u32(12)?;
    match t {
        // URLs de podcast: UTF-8 sin subcabecera.
        15 | 16 => Ok(Some(String::from_utf8_lossy(r.slice(h, total - h)?).into_owned())),
        1..=14 | 17..=49 | 200..=299 | 300..=399 => {
            // Subcabecera: codificación (1 = UTF-16LE, 2 = UTF-8), longitud, 2 campos, texto.
            let enc = r.u32(h)?;
            let len = r.u32(h + 4)? as usize;
            let bytes = r.slice(h + 16, len)?;
            Ok(Some(if enc == 2 {
                String::from_utf8_lossy(bytes).into_owned()
            } else {
                let u: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&u)
            }))
        }
        _ => Ok(None),
    }
}

/// Convierte una fecha de iTunesCDB (hora local, segundos desde 1904) a segundos Unix en UTC.
pub fn mac_to_unix(t: u32) -> Option<i64> {
    (t != 0).then(|| crate::localtime::local_to_utc(t as i64 - MAC_EPOCH_OFFSET))
}

/// Segundos Unix en UTC → fecha de iTunesCDB (hora local, segundos desde 1904).
pub fn unix_to_mac(t: i64) -> u32 {
    (crate::localtime::utc_to_local(t) + MAC_EPOCH_OFFSET) as u32
}
