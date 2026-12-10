//! Lotes: muchas operaciones (añadir, editar, borrar, listas) con una sola escritura de la
//! base de datos en el iPod.
//!
//! `Ipod::batch` copia la base (`iTunes`, `Artwork` y `SysInfoExtended`) a una carpeta
//! temporal del equipo. El lote se usa como un `Ipod` más (implementa `Deref<Target = Ipod>`):
//! las operaciones leen y escriben esa copia, que es mucho más rápido que el iPod. El audio
//! de las canciones nuevas sí se copia directamente al iPod; el de las borradas se quita al
//! confirmar.
//!
//! - `commit` copia al iPod solo los archivos de la base que han cambiado (cada uno con
//!   escritura temporal + renombrar; iTunesCDB el último), borra el audio pendiente y limpia.
//! - `abort`, o soltar el lote sin confirmar, deja el iPod como estaba y borra el audio que
//!   se hubiera copiado.
//!
//! Mientras el lote está abierto no hay que usar el `Ipod` original para escribir.

use crate::{Error, Ipod, Result};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Estado compartido por el `Ipod` de trabajo de un lote.
#[derive(Debug)]
pub(crate) struct Staging {
    /// `iPod_Control/Music` del iPod de verdad.
    pub music: PathBuf,
    /// Audio copiado al iPod durante el lote (se borra si se cancela).
    pub added: Mutex<Vec<PathBuf>>,
    /// Audio que hay que borrar del iPod al confirmar.
    pub deleted: Mutex<Vec<PathBuf>>,
}

/// Carpetas de la base que se copian y se devuelven (en este orden: iTunes al final).
const DIRS: [&str; 2] = ["Artwork", "iTunes"];

/// Archivos que no se copian al lote: temporales de SQLite y `iTunesControl` (20 MB que
/// ipodkit nunca lee ni cambia). Al confirmar tampoco se tocan.
fn skip(name: &str) -> bool {
    name == "iTunesControl"
        || name.ends_with("-journal") || name.ends_with("-wal") || name.ends_with("-shm") || name.ends_with(".tmp")
}

fn hash(p: &Path) -> Result<(u64, [u8; 20])> {
    let data = std::fs::read(p)?;
    Ok((data.len() as u64, Sha1::digest(&data).into()))
}

/// Archivos de `dir` (relativos a `base`) con su tamaño y SHA1.
fn snapshot(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, (u64, [u8; 20])>) -> Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        if e.file_type()?.is_dir() {
            snapshot(base, &p, out)?;
        } else if !skip(&e.file_name().to_string_lossy()) {
            out.insert(p.strip_prefix(base).unwrap().to_path_buf(), hash(&p)?);
        }
    }
    Ok(())
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else if !skip(&e.file_name().to_string_lossy()) {
            std::fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

/// Lo que ha hecho `Batch::commit`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchSummary {
    /// Archivos de la base escritos en el iPod (relativos a `iPod_Control`).
    pub written: Vec<PathBuf>,
    /// Archivos de la base quitados del iPod (p. ej. un .ithmb vacío).
    pub removed: Vec<PathBuf>,
    /// Archivos de audio borrados del iPod.
    pub audio_deleted: usize,
}

/// Un lote abierto con `Ipod::batch`.
pub struct Batch {
    /// `iPod_Control` del iPod de verdad.
    target: PathBuf,
    stage: Ipod,
    dir: PathBuf,
    /// Estado de la base al abrir el lote (relativo a `iPod_Control`).
    before: BTreeMap<PathBuf, (u64, [u8; 20])>,
    done: bool,
}

impl std::ops::Deref for Batch {
    type Target = Ipod;
    fn deref(&self) -> &Ipod {
        &self.stage
    }
}

impl Ipod {
    /// Abre un lote sobre este iPod. Ver el módulo [`crate::batch`].
    pub fn batch(&self) -> Result<Batch> {
        if self.staging.is_some() {
            return Err(Error::Format("ya es un lote: no se pueden anidar".into()));
        }
        let dir = std::env::temp_dir().join(format!("ipodkit-lote-{}-{:016x}", std::process::id(), crate::add::random_u64()));
        let r = (|| -> Result<Batch> {
            let ctl = dir.join("iPod_Control");
            for d in DIRS {
                let src = self.control_dir().join(d);
                if src.is_dir() {
                    copy_dir(&src, &ctl.join(d))?;
                }
            }
            std::fs::create_dir_all(ctl.join("Device"))?;
            std::fs::copy(self.control_dir().join("Device").join("SysInfoExtended"), ctl.join("Device").join("SysInfoExtended"))?;
            let mut before = BTreeMap::new();
            for d in DIRS {
                snapshot(&ctl, &ctl.join(d), &mut before)?;
            }
            let stage = Ipod {
                root: dir.clone(),
                staging: Some(Arc::new(Staging {
                    music: self.control_dir().join("Music"),
                    added: Mutex::new(Vec::new()),
                    deleted: Mutex::new(Vec::new()),
                })),
            };
            Ok(Batch { target: self.control_dir(), stage, dir: dir.clone(), before, done: false })
        })();
        if r.is_err() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        r
    }

    /// `iPod_Control/Music` donde va el audio (en un lote, el del iPod de verdad).
    pub(crate) fn music_dir(&self) -> PathBuf {
        match &self.staging {
            Some(s) => s.music.clone(),
            None => self.control_dir().join("Music"),
        }
    }

    /// Anota un archivo de audio recién copiado (en un lote, para borrarlo si se cancela).
    pub(crate) fn note_added_audio(&self, path: &Path) {
        if let Some(s) = &self.staging {
            s.added.lock().unwrap().push(path.to_path_buf());
        }
    }

    /// Borra un archivo de audio (en un lote, al confirmar). No es error que no exista.
    pub(crate) fn delete_audio(&self, path: &Path) -> Result<()> {
        if let Some(s) = &self.staging {
            let mut added = s.added.lock().unwrap();
            if let Some(i) = added.iter().position(|p| p == path) {
                // Añadido y borrado en el mismo lote: ya no hace falta.
                added.remove(i);
            } else {
                s.deleted.lock().unwrap().push(path.to_path_buf());
                return Ok(());
            }
        }
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

impl Batch {
    /// Carpeta temporal donde está la copia de trabajo.
    pub fn work_dir(&self) -> &Path {
        &self.dir
    }

    /// Escribe en el iPod los cambios del lote.
    pub fn commit(mut self) -> Result<BatchSummary> {
        let ctl = self.dir.join("iPod_Control");
        let mut after = BTreeMap::new();
        for d in DIRS {
            snapshot(&ctl, &ctl.join(d), &mut after)?;
        }
        let mut changed: Vec<&PathBuf> = after.iter().filter(|(p, h)| self.before.get(*p) != Some(h)).map(|(p, _)| p).collect();
        // iTunesCDB/iTunesDB al final: es la base que el iPod mira primero.
        changed.sort_by_key(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_string();
            (n == "iTunesCDB" || n == "iTunesDB", p.starts_with("iTunes"), (*p).clone())
        });
        let mut out = BatchSummary::default();
        for rel in changed {
            let dst = self.target.join(rel);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut tmp = dst.clone().into_os_string();
            tmp.push(".ipodkit.tmp");
            std::fs::copy(ctl.join(rel), &tmp)?;
            std::fs::rename(&tmp, &dst)?;
            out.written.push(rel.clone());
        }
        for rel in self.before.keys().filter(|p| !after.contains_key(*p)) {
            match std::fs::remove_file(self.target.join(rel)) {
                Ok(()) => out.removed.push(rel.clone()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        self.done = true; // a partir de aquí la base del iPod ya es la nueva
        let s = self.stage.staging.as_ref().unwrap();
        for p in s.deleted.lock().unwrap().drain(..) {
            match std::fs::remove_file(&p) {
                Ok(()) => out.audio_deleted += 1,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        s.added.lock().unwrap().clear();
        let _ = std::fs::remove_dir_all(&self.dir);
        Ok(out)
    }

    /// Descarta el lote: el iPod queda como estaba y se borra el audio copiado.
    pub fn abort(mut self) -> Result<()> {
        self.rollback()
    }

    fn rollback(&mut self) -> Result<()> {
        if self.done {
            return Ok(());
        }
        self.done = true;
        let mut first_err = None;
        if let Some(s) = &self.stage.staging {
            for p in s.added.lock().unwrap().drain(..) {
                if let Err(e) = std::fs::remove_file(&p) {
                    if e.kind() != std::io::ErrorKind::NotFound && first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
            s.deleted.lock().unwrap().clear();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
        match first_err {
            Some(e) => Err(e.into()),
            None => Ok(()),
        }
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        let _ = self.rollback();
    }
}
