//! ipodkit: lectura de la biblioteca musical de un iPod (clásico / nano) sin iTunes.
//!
//! De momento la librería es de **solo lectura**. Entiende:
//! - `iPod_Control/Device/SysInfoExtended` (modelo, número de serie, FireWireGUID…)
//! - `iPod_Control/iTunes/iTunesDB` o `iTunesCDB` (base de datos binaria, comprimida o no)
//! - `iPod_Control/iTunes/iTunes Library.itlp/*.itdb` (bases SQLite usadas desde el nano 5G)
//! - Firmas hashAB de `Locations.itdb.cbk` y de la cabecera de iTunesCDB (verificación)

pub mod add;
pub mod artwork;
pub mod audio;
pub mod batch;
pub mod cbk;
pub mod check;
pub mod device;
pub mod hashab;
pub mod itunesdb;
pub mod library;
pub mod localtime;
pub mod edit;
pub mod ffi;
pub mod playlist;
pub mod remove;
pub mod volume;
pub mod smart;
pub mod smarttext;
pub mod stats;
pub mod sysinfo;
pub mod tree;
pub mod writer;

mod bytes;

pub use device::Ipod;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("E/S: {0}")]
    Io(#[from] std::io::Error),
    #[error("plist: {0}")]
    Plist(#[from] plist::Error),
    #[error("SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("formato no válido: {0}")]
    Format(String),
    #[error("no se encuentra {0}")]
    NotFound(String),
    /// Problema con la unidad (expulsar, montar…).
    #[error("{0}")]
    Device(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn fmt_err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Format(msg.into()))
}
