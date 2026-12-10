//! Lectura de etiquetas y propiedades de un archivo de audio (de momento sólo MP3).

use crate::{Error, Result};
use lofty::file::{AudioFile, FileType, TaggedFileExt};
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
}

impl AudioKind {
    pub fn extension(self) -> &'static str {
        match self {
            AudioKind::Mp3 => "mp3",
        }
    }
    /// Marca de 4 letras del tipo de archivo (mhit 0x18 y location.extension).
    pub fn marker(self) -> u32 {
        match self {
            AudioKind::Mp3 => u32::from_be_bytes(*b"MP3 "),
        }
    }
    /// avformat_info.audio_format (valor observado en iTunes para MP3).
    pub fn avformat(self) -> i64 {
        match self {
            AudioKind::Mp3 => 301,
        }
    }
}

impl TrackInfo {
    pub fn from_file(path: &Path) -> Result<Self> {
        let file = lofty::read_from_path(path).map_err(|e| Error::Format(format!("{}: {e}", path.display())))?;
        let kind = match file.file_type() {
            FileType::Mpeg => AudioKind::Mp3,
            other => return Err(Error::Format(format!("formato no soportado todavía: {other:?} (sólo MP3)"))),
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
