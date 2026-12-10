//! Lectura de etiquetas y propiedades de un archivo de audio (MP3 y AAC/M4A).

use crate::{Error, Result};
use lofty::config::ParseOptions;
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::mp4::{Mp4Codec, Mp4File};
use lofty::picture::PictureType;
use lofty::tag::{Accessor, ItemKey};
use std::path::Path;

/// Metadatos de una canción para añadirla al iPod. Se puede rellenar a mano
/// o con [`TrackInfo::from_file`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackInfo {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub comment: Option<String>,
    pub year: u32,
    pub track_number: u32,
    pub track_count: u32,
    pub disc_number: u32,
    pub disc_count: u32,
    pub duration_ms: u32,
    pub bitrate_kbps: u32,
    pub sample_rate: u32,
    pub channels: u8,
    pub kind: AudioKind,
    /// Portada (JPEG/PNG tal cual). Por defecto, la incrustada en el archivo.
    pub artwork: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AudioKind {
    #[default]
    Mp3,
    /// AAC en contenedor MPEG-4 (.m4a). Apple Lossless no está soportado.
    M4a,
}

impl AudioKind {
    pub fn extension(self) -> &'static str {
        match self {
            AudioKind::Mp3 => "mp3",
            AudioKind::M4a => "m4a",
        }
    }
    /// Marca de 4 letras del tipo de archivo (mhit 0x18 y location.extension).
    pub fn marker(self) -> u32 {
        match self {
            AudioKind::Mp3 => u32::from_be_bytes(*b"MP3 "),
            AudioKind::M4a => u32::from_be_bytes(*b"M4A "),
        }
    }
    /// avformat_info.audio_format: 301 observado en iTunes para MP3; 502 para AAC según libgpod.
    pub fn avformat(self) -> i64 {
        match self {
            AudioKind::Mp3 => 301,
            AudioKind::M4a => 502,
        }
    }
    /// mhit 0x1C/0x1D por defecto: (MP3 de bitrate variable, es MP3). En MP3 de iTunes
    /// 0x1D vale 1 y 0x1C indica VBR; en AAC ambos son 0.
    pub fn type_bytes(self) -> (u8, u8) {
        match self {
            AudioKind::Mp3 => (0, 1),
            AudioKind::M4a => (0, 0),
        }
    }
    /// Descripción del tipo (mhod 6 y location_kind_map), en español o inglés.
    pub fn kind_name(self, spanish: bool) -> &'static str {
        match (self, spanish) {
            (AudioKind::Mp3, true) => "Archivo de audio MPEG",
            (AudioKind::Mp3, false) => "MPEG audio file",
            (AudioKind::M4a, true) => "Archivo de audio AAC",
            (AudioKind::M4a, false) => "AAC audio file",
        }
    }
}

impl TrackInfo {
    pub fn from_file(path: &Path) -> Result<Self> {
        let file = lofty::read_from_path(path).map_err(|e| Error::Format(format!("{}: {e}", path.display())))?;
        let kind = match file.file_type() {
            FileType::Mpeg => AudioKind::Mp3,
            FileType::Mp4 => {
                let mut f = std::fs::File::open(path)?;
                let mp4 = Mp4File::read_from(&mut f, ParseOptions::new())
                    .map_err(|e| Error::Format(format!("{}: {e}", path.display())))?;
                match mp4.properties().codec() {
                    Mp4Codec::AAC => AudioKind::M4a,
                    other => {
                        return Err(Error::Format(format!("MPEG-4 con códec {other:?} no soportado (sólo AAC)")));
                    }
                }
            }
            other => return Err(Error::Format(format!("formato no soportado todavía: {other:?} (sólo MP3 y AAC)"))),
        };
        let props = file.properties();
        let mut info = TrackInfo {
            duration_ms: props.duration().as_millis() as u32,
            bitrate_kbps: props.audio_bitrate().unwrap_or(0),
            sample_rate: props.sample_rate().unwrap_or(0),
            channels: props.channels().unwrap_or(0),
            kind,
            ..Default::default()
        };
        if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
            let s = |k: &ItemKey| tag.get_string(k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
            info.title = tag.title().map(|t| t.trim().to_owned()).unwrap_or_default();
            info.artist = tag.artist().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
            info.album = tag.album().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
            info.genre = tag.genre().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
            info.comment = tag.comment().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
            info.album_artist = s(&ItemKey::AlbumArtist);
            info.composer = s(&ItemKey::Composer);
            info.year = tag.year().unwrap_or(0);
            info.track_number = tag.track().unwrap_or(0);
            info.track_count = tag.track_total().unwrap_or(0);
            info.disc_number = tag.disk().unwrap_or(0);
            info.disc_count = tag.disk_total().unwrap_or(0);
            let pics = tag.pictures();
            info.artwork = pics
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or(pics.first())
                .map(|p| p.data().to_vec());
        }
        if info.title.is_empty() {
            info.title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        }
        Ok(info)
    }

    /// Artista del álbum efectivo (si no hay, el de la pista).
    pub fn effective_album_artist(&self) -> Option<&str> {
        self.album_artist.as_deref().or(self.artist.as_deref())
    }
}
