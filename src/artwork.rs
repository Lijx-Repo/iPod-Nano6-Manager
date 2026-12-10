//! Carátulas: `iPod_Control/Artwork/ArtworkDB` + archivos `F<formato>_<n>.ithmb`.
//!
//! ```text
//! mhfd                         cabecera (0x1C: siguiente id de imagen libre)
//! ├─ mhsd 1 → mhli → mhii*     imágenes: id (0x10), dbid de canción (0x14), tamaño original + 1 (0x30)
//! │                 └─ mhod 2 → mhni   una por formato: formato (0x10), offset en el .ithmb (0x14),
//! │                                    tamaño (0x18), alto (0x20), ancho (0x22) + mhod 3 con el archivo
//! ├─ mhsd 2 → mhla             (álbumes de fotos; vacío en un nano de música)
//! └─ mhsd 3 → mhlf → mhif*     formatos: id (0x10), bytes por imagen (0x14)
//! ```
//! Las imágenes se guardan en RGB565 little-endian, una tras otra en cada `.ithmb`.

use crate::tree::{Body, Chunk};
use crate::{fmt_err, Error, Result};
use image::imageops::FilterType;
use image::RgbImage;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Distancia máxima (media por canal, 0–255) para considerar que dos portadas son la misma.
pub const MATCH_THRESHOLD: f64 = 20.0;

/// Un formato de imagen del iPod.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    pub image_size: u32,
    /// Nombre del .ithmb tal como figura en ArtworkDB (p. ej. `F1073_1.ithmb`).
    pub file: String,
}

#[derive(Debug, Clone)]
pub struct ArtworkDb {
    pub header: Vec<u8>,
    pub datasets: Vec<Chunk>,
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b[off..off + 4].try_into().unwrap())
}
fn u16_at(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes(b[off..off + 2].try_into().unwrap())
}

/// Datos del mhni contenido en un mhod de tipo 2 (el mhni va en los datos del mhod).
fn mhni_of(m: &Chunk) -> Option<&[u8]> {
    match &m.body {
        Body::Leaf(d) if m.header_u32(12) == Some(2) && d.len() >= 0x2C && &d[..4] == b"mhni" => Some(d),
        _ => None,
    }
}

/// Nombre de archivo del mhod 3 que va dentro del mhni (`:F1073_1.ithmb`).
fn mhni_file(d: &[u8]) -> Option<String> {
    let hlen = u32_at(d, 4) as usize;
    let m = d.get(hlen..)?;
    if m.len() < 36 || &m[..4] != b"mhod" || u32_at(m, 12) != 3 {
        return None;
    }
    let len = u32_at(m, 24) as usize;
    let enc = u32_at(m, 28);
    let bytes = m.get(36..36 + len)?;
    let s = if enc == 2 {
        let u: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    Some(s.trim_start_matches(':').replace(':', "/"))
}

impl ArtworkDb {
    pub fn parse(file: &[u8]) -> Result<Self> {
        if file.len() < 12 || &file[..4] != b"mhfd" {
            return fmt_err("ArtworkDB no empieza por 'mhfd'");
        }
        let hlen = u32_at(file, 4) as usize;
        let total = u32_at(file, 8) as usize;
        if total != file.len() || hlen > total {
            return fmt_err("tamaño de ArtworkDB incoherente");
        }
        Ok(Self { header: file[..hlen].to_vec(), datasets: Chunk::parse_all(&file[hlen..])? })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.header.clone();
        for d in &self.datasets {
            d.write(&mut out);
        }
        let n = self.datasets.len() as u32;
        out[0x14..0x18].copy_from_slice(&n.to_le_bytes());
        let total = out.len() as u32;
        out[8..12].copy_from_slice(&total.to_le_bytes());
        out
    }

    fn list(&self, kind: u32) -> Option<&[Chunk]> {
        let sd = self.datasets.iter().find(|d| d.header_u32(12) == Some(kind))?;
        Some(sd.children().first()?.children())
    }

    fn list_mut(&mut self, kind: u32) -> Option<&mut Vec<Chunk>> {
        let sd = self.datasets.iter_mut().find(|d| d.header_u32(12) == Some(kind))?;
        sd.children_mut()?.first_mut()?.children_mut()
    }

    /// Imágenes (mhii).
    pub fn images(&self) -> &[Chunk] {
        self.list(1).unwrap_or(&[])
    }

    pub fn next_id(&self) -> u32 {
        u32_at(&self.header, 0x1C)
    }

    /// Formatos, con sus dimensiones y archivo tomados de una imagen existente.
    pub fn formats(&self) -> Result<Vec<Format>> {
        let sample = self.images().first().ok_or_else(|| Error::Format("ArtworkDB sin imágenes de referencia".into()))?;
        let mut out = Vec::new();
        for mhif in self.list(3).unwrap_or(&[]) {
            let id = mhif.header_u32(0x10).unwrap_or(0);
            let image_size = mhif.header_u32(0x14).unwrap_or(0);
            let ni = sample
                .children()
                .iter()
                .filter_map(mhni_of)
                .find(|d| u32_at(d, 0x10) == id)
                .ok_or_else(|| Error::Format(format!("formato {id} sin mhni de referencia")))?;
            let (height, width) = (u16_at(ni, 0x20) as u32, u16_at(ni, 0x22) as u32);
            if width * height * 2 != image_size {
                return fmt_err(format!("formato {id}: {width}x{height} no cuadra con {image_size} bytes (¿no es RGB565?)"));
            }
            let file = mhni_file(ni).ok_or_else(|| Error::Format(format!("formato {id} sin nombre de archivo")))?;
            out.push(Format { id, width, height, image_size, file });
        }
        Ok(out)
    }

    /// Añade una imagen para la canción `dbid`. `source` es la imagen original (JPEG/PNG).
    /// Escribe los .ithmb en `artwork_dir` y devuelve el id de la imagen.
    /// No guarda ArtworkDB: hay que llamar a `to_bytes` y escribirlo después.
    pub fn add_image(&mut self, artwork_dir: &Path, dbid: u64, source: &[u8]) -> Result<u32> {
        let img = image::load_from_memory(source).map_err(|e| Error::Format(format!("imagen no válida: {e}")))?;
        let formats = self.formats()?;
        let id = self.next_id();
        let mut mhii = self.images().first().cloned().ok_or_else(|| Error::Format("sin imagen plantilla".into()))?;

        // Escribir cada tamaño al final de su .ithmb.
        let mut offsets = Vec::new();
        for f in &formats {
            let px = render_rgb565(&img, f.width, f.height);
            let path = ithmb_path(artwork_dir, &f.file);
            let offset = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if offset % f.image_size as u64 != 0 {
                return fmt_err(format!("{} no tiene un tamaño múltiplo de {}", path.display(), f.image_size));
            }
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
            file.write_all(&px)?;
            offsets.push((f.id, offset as u32));
        }

        mhii.set_header_u32(0x10, id);
        if mhii.header.len() >= 0x1C {
            mhii.header[0x14..0x1C].copy_from_slice(&dbid.to_le_bytes());
        }
        mhii.set_header_u32(0x30, source.len() as u32 + 1);
        for m in mhii.children_mut().into_iter().flatten() {
            let fmt = mhni_of(m).map(|d| u32_at(d, 0x10));
            if let (Some(fmt), Body::Leaf(d)) = (fmt, &mut m.body) {
                if let Some((_, off)) = offsets.iter().find(|(f, _)| *f == fmt) {
                    d[0x14..0x18].copy_from_slice(&off.to_le_bytes());
                }
            }
        }
        self.list_mut(1).ok_or_else(|| Error::Format("ArtworkDB sin lista de imágenes".into()))?.push(mhii);
        self.header[0x1C..0x20].copy_from_slice(&(id + 1).to_le_bytes());
        Ok(id)
    }

    /// Busca una imagen ya guardada que sea la misma que `source`, como hace iTunes para
    /// que las canciones compartan portada:
    /// 1. mismo tamaño original (iTunes lo guarda en mhii 0x30 como tamaño + 1);
    /// 2. confirmación visual en el formato más pequeño, con margen porque iTunes reduce
    ///    las imágenes con otro algoritmo (misma portada ≈ 10, distintas ≳ 36 en pruebas reales).
    ///
    /// `prefer`: ids que se prueban primero (p. ej. los de otras canciones del mismo álbum).
    pub fn find_existing(&self, artwork_dir: &Path, source: &[u8], prefer: &[u32]) -> Result<Option<u32>> {
        let size_tag = source.len() as u32 + 1;
        let mut candidates: Vec<u32> = self
            .images()
            .iter()
            .filter(|m| m.header_u32(0x30) == Some(size_tag))
            .filter_map(|m| m.header_u32(0x10))
            .collect();
        if candidates.is_empty() {
            return Ok(None);
        }
        candidates.sort_by_key(|id| !prefer.contains(id));

        let formats = self.formats()?;
        let small = formats.iter().min_by_key(|f| f.image_size).ok_or_else(|| Error::Format("sin formatos".into()))?;
        let img = image::load_from_memory(source).map_err(|e| Error::Format(format!("imagen no válida: {e}")))?;
        let ours = render_rgb565(&img, small.width, small.height);
        for id in candidates {
            let (_, _, px) = self.read_image(artwork_dir, id, small.id)?;
            if rgb565_distance(&ours, &px) < MATCH_THRESHOLD {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    /// Cambia la canción de referencia (dbid, mhii 0x14) de una imagen.
    pub fn set_image_owner(&mut self, id: u32, dbid: u64) {
        if let Some(m) = self.list_mut(1).and_then(|l| l.iter_mut().find(|m| m.header_u32(0x10) == Some(id))) {
            if m.header.len() >= 0x1C {
                m.header[0x14..0x1C].copy_from_slice(&dbid.to_le_bytes());
            }
        }
    }

    /// Canción de referencia (dbid) de una imagen.
    pub fn image_owner(&self, id: u32) -> Option<u64> {
        let m = self.images().iter().find(|m| m.header_u32(0x10) == Some(id))?;
        Some(u64::from_le_bytes(m.header.get(0x14..0x1C)?.try_into().ok()?))
    }

    /// Quita una imagen y compacta los .ithmb: cada archivo se reescribe sólo con las
    /// imágenes que quedan, en el mismo orden, y se actualizan sus offsets.
    /// No guarda ArtworkDB: hay que llamar a `to_bytes` y escribirlo después.
    pub fn remove_image(&mut self, artwork_dir: &Path, id: u32) -> Result<()> {
        let list = self.list_mut(1).ok_or_else(|| Error::Format("ArtworkDB sin lista de imágenes".into()))?;
        let pos = list
            .iter()
            .position(|m| m.header_u32(0x10) == Some(id))
            .ok_or_else(|| Error::NotFound(format!("imagen {id}")))?;
        let removed = list.remove(pos);

        // Archivos afectados: los de la imagen quitada y los de todas las que quedan.
        let mut files: Vec<String> = removed.children().iter().filter_map(mhni_of).filter_map(mhni_file).collect();
        let mut old: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
        let mut new: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
        for m in list.iter() {
            files.extend(m.children().iter().filter_map(mhni_of).filter_map(mhni_file));
        }
        files.sort();
        files.dedup();
        for f in &files {
            old.insert(f.clone(), std::fs::read(ithmb_path(artwork_dir, f)).unwrap_or_default());
            new.insert(f.clone(), Vec::new());
        }

        for m in list.iter_mut() {
            for c in m.children_mut().into_iter().flatten() {
                let Some(file) = mhni_of(c).and_then(mhni_file) else { continue };
                let Body::Leaf(d) = &mut c.body else { continue };
                let (off, size) = (u32_at(d, 0x14) as usize, u32_at(d, 0x18) as usize);
                let src = old[&file]
                    .get(off..off + size)
                    .ok_or_else(|| Error::Format(format!("imagen {} fuera de {file}", u32_at(d, 0x10))))?;
                let dst = new.get_mut(&file).unwrap();
                d[0x14..0x18].copy_from_slice(&(dst.len() as u32).to_le_bytes());
                dst.extend_from_slice(src);
            }
        }

        // Escritura atómica de cada archivo: temporal + renombrar.
        for (f, data) in &new {
            let path = ithmb_path(artwork_dir, f);
            let tmp = path.with_extension("ithmb.tmp");
            std::fs::write(&tmp, data)?;
            std::fs::rename(&tmp, &path)?;
        }
        Ok(())
    }

    /// Lee una imagen ya guardada (para comprobaciones): (ancho, alto, píxeles RGB565).
    pub fn read_image(&self, artwork_dir: &Path, id: u32, format: u32) -> Result<(u32, u32, Vec<u8>)> {
        let mhii = self
            .images()
            .iter()
            .find(|m| m.header_u32(0x10) == Some(id))
            .ok_or_else(|| Error::NotFound(format!("imagen {id}")))?;
        let ni = mhii
            .children()
            .iter()
            .filter_map(mhni_of)
            .find(|d| u32_at(d, 0x10) == format)
            .ok_or_else(|| Error::NotFound(format!("formato {format} de la imagen {id}")))?;
        let (off, size) = (u32_at(ni, 0x14) as usize, u32_at(ni, 0x18) as usize);
        let (h, w) = (u16_at(ni, 0x20) as u32, u16_at(ni, 0x22) as u32);
        let file = std::fs::read(ithmb_path(artwork_dir, &mhni_file(ni).unwrap_or_default()))?;
        let px = file.get(off..off + size).ok_or_else(|| Error::Format("imagen fuera del .ithmb".into()))?;
        Ok((w, h, px.to_vec()))
    }
}

/// Diferencia media por canal (0–255) entre dos imágenes RGB565 del mismo tamaño.
pub fn rgb565_distance(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return f64::MAX;
    }
    let ch = |v: u16| [((v >> 11) * 255 / 31) as i32, (((v >> 5) & 63) * 255 / 63) as i32, ((v & 31) * 255 / 31) as i32];
    let mut sum = 0u64;
    for (x, y) in a.chunks_exact(2).zip(b.chunks_exact(2)) {
        let (p, q) = (ch(u16::from_le_bytes([x[0], x[1]])), ch(u16::from_le_bytes([y[0], y[1]])));
        sum += (0..3).map(|i| (p[i] - q[i]).unsigned_abs() as u64).sum::<u64>();
    }
    sum as f64 / (a.len() / 2 * 3) as f64
}

fn ithmb_path(dir: &Path, file: &str) -> PathBuf {
    dir.join(file)
}

/// Escala la imagen para llenar `w`×`h` (recortando el centro si no es cuadrada)
/// y la convierte a RGB565 little-endian.
pub fn render_rgb565(img: &image::DynamicImage, w: u32, h: u32) -> Vec<u8> {
    let rgb: RgbImage = if img.width() == w && img.height() == h {
        img.to_rgb8()
    } else {
        img.resize_to_fill(w, h, FilterType::Lanczos3).to_rgb8()
    };
    let mut out = Vec::with_capacity((w * h * 2) as usize);
    for p in rgb.pixels() {
        let [r, g, b] = p.0;
        let v: u16 = ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3);
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Convierte RGB565 little-endian a una imagen RGB (para comprobaciones o vistas previas).
pub fn rgb565_to_image(w: u32, h: u32, px: &[u8]) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let i = ((y * w + x) * 2) as usize;
        let v = u16::from_le_bytes([px[i], px[i + 1]]);
        let (r, g, b) = (v >> 11, (v >> 5) & 63, v & 31);
        image::Rgb([(r * 255 / 31) as u8, (g * 255 / 63) as u8, (b * 255 / 31) as u8])
    })
}

/// Portada de una canción, lista para mostrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    /// Id de la imagen en ArtworkDB.
    pub image_id: u32,
    pub width: u32,
    pub height: u32,
    /// Píxeles RGB de 8 bits por canal, fila a fila (`width * height * 3` bytes).
    pub rgb: Vec<u8>,
}

impl Cover {
    /// Codifica la portada en PNG.
    pub fn to_png(&self) -> Result<Vec<u8>> {
        let img = RgbImage::from_raw(self.width, self.height, self.rgb.clone())
            .ok_or_else(|| Error::Format("tamaño de portada incoherente".into()))?;
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .map_err(|e| Error::Format(format!("no se puede codificar en PNG: {e}")))?;
        Ok(out)
    }
}

impl crate::Ipod {
    /// Portada de la canción `dbid`, o `None` si no tiene. El iPod guarda cada portada en
    /// varios tamaños: se elige el menor que mida al menos `min_size` píxeles de ancho
    /// (con 0, o si ninguno llega, el mayor).
    pub fn track_artwork(&self, dbid: u64, min_size: u32) -> Result<Option<Cover>> {
        let track = self
            .database()?
            .tracks
            .into_iter()
            .find(|t| t.dbid == dbid)
            .ok_or_else(|| Error::NotFound(format!("canción con dbid {dbid:#x}")))?;
        if track.artwork_id == 0 {
            return Ok(None);
        }
        let path = self.artwork_dir().join("ArtworkDB");
        if !path.exists() {
            return Ok(None);
        }
        let art = ArtworkDb::parse(&std::fs::read(&path)?)?;
        let image_id = track.artwork_id;
        let mhii = art
            .images()
            .iter()
            .find(|m| m.header_u32(0x10) == Some(image_id))
            .ok_or_else(|| Error::Format(format!("la canción apunta a la imagen {image_id}, que no está en ArtworkDB")))?;
        // Formatos que tiene esta imagen, con su ancho.
        let mut sizes: Vec<(u32, u32)> = mhii
            .children()
            .iter()
            .filter_map(mhni_of)
            .map(|d| (u16_at(d, 0x22) as u32, u32_at(d, 0x10)))
            .collect();
        sizes.sort();
        let &(_, format) = sizes
            .iter()
            .find(|(w, _)| min_size > 0 && *w >= min_size)
            .or(sizes.last())
            .ok_or_else(|| Error::Format(format!("la imagen {image_id} no tiene ningún tamaño")))?;
        let (width, height, px) = art.read_image(&self.artwork_dir(), image_id, format)?;
        let rgb = rgb565_to_image(width, height, &px).into_raw();
        Ok(Some(Cover { image_id, width, height, rgb }))
    }
}
