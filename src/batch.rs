//! Batches: many operations (add, edit, remove, playlists) with a single write of the
//! database to the iPod.
//!
//! `Ipod::batch` copies the database (`iTunes`, `Artwork` and `SysInfoExtended`) to a
//! temporary folder on the computer. The batch is used like any other `Ipod` (it implements
//! `Deref<Target = Ipod>`): operations read and write that copy, which is much faster than
//! the iPod. Audio for new tracks is copied straight to the iPod; audio for removed tracks
//! is deleted on commit.
//!
//! - `commit` copies to the iPod only the database files that changed (each one written to a
//!   temporary file and renamed; iTunesCDB last), deletes the pending audio and cleans up.
//! - `abort`, or dropping the batch without committing, leaves the iPod as it was and deletes
//!   any audio that was copied.
//!
//! While the batch is open, do not use the original `Ipod` for writing.

use crate::{Error, Ipod, Result};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// State shared by a batch's working `Ipod`.
#[derive(Debug)]
pub(crate) struct Staging {
    /// `iPod_Control/Music` of the real iPod.
    pub music: PathBuf,
    /// Audio copied to the iPod during the batch (deleted if the batch is aborted).
    pub added: Mutex<Vec<PathBuf>>,
    /// Audio to delete from the iPod on commit.
    pub deleted: Mutex<Vec<PathBuf>>,
}

/// Database folders that are copied out and back (in this order: iTunes last).
const DIRS: [&str; 2] = ["Artwork", "iTunes"];

/// Files not copied to the batch: SQLite temporaries and `iTunesControl` (20 MB that
/// ipodkit never reads or changes). They are not touched on commit either.
fn skip(name: &str) -> bool {
    name == "iTunesControl"
        || name.ends_with("-journal") || name.ends_with("-wal") || name.ends_with("-shm") || name.ends_with(".tmp")
}

fn hash(p: &Path) -> Result<(u64, [u8; 20])> {
    let data = std::fs::read(p)?;
    Ok((data.len() as u64, Sha1::digest(&data).into()))
}

/// Files in `dir` (relative to `base`) with their size and SHA1.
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

/// What `Batch::commit` did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchSummary {
    /// Database files written to the iPod (relative to `iPod_Control`).
    pub written: Vec<PathBuf>,
    /// Database files removed from the iPod (e.g. an empty .ithmb).
    pub removed: Vec<PathBuf>,
    /// Audio files deleted from the iPod.
    pub audio_deleted: usize,
}

/// A batch opened with `Ipod::batch`.
pub struct Batch {
    /// `iPod_Control` of the real iPod.
    target: PathBuf,
    stage: Ipod,
    dir: PathBuf,
    /// Database state when the batch was opened (relative to `iPod_Control`).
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
    /// Opens a batch on this iPod. See the [`crate::batch`] module.
    pub fn batch(&self) -> Result<Batch> {
        if self.staging.is_some() {
            return Err(Error::Format("already a batch: batches cannot be nested".into()));
        }
        let dir = std::env::temp_dir().join(format!("ipodkit-batch-{}-{:016x}", std::process::id(), crate::add::random_u64()));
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

    /// `iPod_Control/Music` where the audio goes (in a batch, the real iPod's).
    pub(crate) fn music_dir(&self) -> PathBuf {
        match &self.staging {
            Some(s) => s.music.clone(),
            None => self.control_dir().join("Music"),
        }
    }

    /// Records a freshly copied audio file (in a batch, so it can be deleted on abort).
    pub(crate) fn note_added_audio(&self, path: &Path) {
        if let Some(s) = &self.staging {
            s.added.lock().unwrap().push(path.to_path_buf());
        }
    }

    /// Deletes an audio file (in a batch, on commit). A missing file is not an error.
    pub(crate) fn delete_audio(&self, path: &Path) -> Result<()> {
        if let Some(s) = &self.staging {
            let mut added = s.added.lock().unwrap();
            if let Some(i) = added.iter().position(|p| p == path) {
                // Added and removed in the same batch: no longer needed.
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
    /// Temporary folder holding the working copy.
    pub fn work_dir(&self) -> &Path {
        &self.dir
    }

    /// Writes the batch's changes to the iPod.
    pub fn commit(mut self) -> Result<BatchSummary> {
        let ctl = self.dir.join("iPod_Control");
        let mut after = BTreeMap::new();
        for d in DIRS {
            snapshot(&ctl, &ctl.join(d), &mut after)?;
        }
        let mut changed: Vec<&PathBuf> = after.iter().filter(|(p, h)| self.before.get(*p) != Some(h)).map(|(p, _)| p).collect();
        // iTunesCDB/iTunesDB last: it is the database the iPod looks at first.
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
        self.done = true; // from here on the iPod's database is the new one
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

    /// Discards the batch: the iPod stays as it was and the copied audio is deleted.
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
