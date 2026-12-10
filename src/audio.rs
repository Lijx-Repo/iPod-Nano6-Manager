//! Lectura de etiquetas y propiedades de un archivo de audio (MP3, AAC y Apple Lossless).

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
    /// Música, audiolibro o podcast. Por defecto, música (audiolibro si el archivo es .m4b).
    pub media_kind: MediaKind,
    /// Portada (JPEG/PNG tal cual). Por defecto, la incrustada en el archivo.
    pub artwork: Option<Vec<u8>>,
}

/// Tipo de contenido: decide en qué menú del iPod aparece y cómo se reproduce.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MediaKind {
    /// Música (menús Canciones, Artistas, Álbumes…).
    #[default]
    Music,
    /// Audiolibro: menú Audiolibros, recuerda por dónde iba y no sale en aleatorio.
    Audiobook,
    /// Podcast: menú Podcasts (agrupado por álbum = programa), recuerda por dónde iba, no
    /// sale en aleatorio y se marca como no escuchado.
    Podcast,
}

impl MediaKind {
    /// Valor de mhit 0xD0 e `item.media_kind`.
    pub fn code(self) -> u32 {
        match self {
            MediaKind::Music => 1,
            MediaKind::Podcast => 4,
            MediaKind::Audiobook => 8,
        }
    }
    /// A partir de mhit 0xD0 / `item.media_kind` (`None` si es otro, p. ej. vídeo).
    pub fn from_code(v: u32) -> Option<Self> {
        match v {
            0 | 1 => Some(MediaKind::Music),
            4 => Some(MediaKind::Podcast),
            8 => Some(MediaKind::Audiobook),
            _ => None,
        }
    }
    /// Recuerda la posición de reproducción y no entra en aleatorio.
    pub fn is_spoken(self) -> bool {
        self != MediaKind::Music
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AudioKind {
    #[default]
    Mp3,
    /// AAC en contenedor MPEG-4 (.m4a; también .m4b).
    M4a,
    /// Apple Lossless (ALAC) en contenedor MPEG-4 (.m4a).
    Alac,
}

impl AudioKind {
    pub fn extension(self) -> &'static str {
        match self {
            AudioKind::Mp3 => "mp3",
            AudioKind::M4a | AudioKind::Alac => "m4a",
        }
    }
    /// Marca de 4 letras del tipo de archivo (mhit 0x18 y location.extension).
    pub fn marker(self) -> u32 {
        match self {
            AudioKind::Mp3 => u32::from_be_bytes(*b"MP3 "),
            AudioKind::M4a | AudioKind::Alac => u32::from_be_bytes(*b"M4A "),
        }
    }
    /// avformat_info.audio_format: 301 observado en iTunes para MP3; 502 para AAC según
    /// libgpod, que usa el mismo valor para todo lo que va en .m4a (también ALAC).
    pub fn avformat(self) -> i64 {
        match self {
            AudioKind::Mp3 => 301,
            AudioKind::M4a | AudioKind::Alac => 502,
        }
    }
    /// mhit 0x1C/0x1D por defecto: (MP3 de bitrate variable, es MP3). En MP3 de iTunes
    /// 0x1D vale 1 y 0x1C indica VBR; en AAC ambos son 0.
    pub fn type_bytes(self) -> (u8, u8) {
        match self {
            AudioKind::Mp3 => (0, 1),
            AudioKind::M4a | AudioKind::Alac => (0, 0),
        }
    }
    /// Descripción del tipo (mhod 6 y location_kind_map), en español o inglés.
    pub fn kind_name(self, spanish: bool) -> &'static str {
        match (self, spanish) {
            (AudioKind::Mp3, true) => "Archivo de audio MPEG",
            (AudioKind::Mp3, false) => "MPEG audio file",
            (AudioKind::M4a, true) => "Archivo de audio AAC",
            (AudioKind::M4a, false) => "AAC audio file",
            (AudioKind::Alac, true) => "Archivo de audio Apple Lossless",
            (AudioKind::Alac, false) => "Apple Lossless audio file",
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
                    Mp4Codec::ALAC => AudioKind::Alac,
                    other => {
                        return Err(Error::Format(format!("MPEG-4 con códec {other:?} no soportado (sólo AAC y Apple Lossless)")));
                    }
                }
            }
            other => return Err(Error::Format(format!("formato no soportado todavía: {other:?} (sólo MP3, AAC y Apple Lossless)"))),
        };
        let props = file.properties();
        let mut info = TrackInfo {
            duration_ms: props.duration().as_millis() as u32,
            bitrate_kbps: props.audio_bitrate().unwrap_or(0),
            sample_rate: props.sample_rate().unwrap_or(0),
            channels: props.channels().unwrap_or(0),
            kind,
            media_kind: if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("m4b")) {
                MediaKind::Audiobook
            } else {
                MediaKind::Music
            },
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
