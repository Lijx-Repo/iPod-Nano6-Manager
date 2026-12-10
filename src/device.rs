//! Punto de entrada: un iPod montado (o una copia de su carpeta `iPod_Control`).

use crate::cbk::{Cbk, CbkCheck};
use crate::itunesdb::{Database, HASHAB_LEN};
use crate::library::SqliteDb;
use crate::sysinfo::SysInfo;
use crate::{Error, Result};
use std::path::{Path, PathBuf};

pub struct Ipod {
    /// Raíz del dispositivo (la carpeta que contiene `iPod_Control`).
    pub root: PathBuf,
}

impl Ipod {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        if !root.join("iPod_Control").is_dir() {
            return Err(Error::NotFound(format!("{}\\iPod_Control", root.display())));
        }
        Ok(Self { root })
    }

    pub fn control_dir(&self) -> PathBuf {
        self.root.join("iPod_Control")
    }
    pub fn itunes_dir(&self) -> PathBuf {
        self.control_dir().join("iTunes")
    }
    pub fn itlp_dir(&self) -> PathBuf {
        self.itunes_dir().join("iTunes Library.itlp")
    }

    pub fn sysinfo(&self) -> Result<SysInfo> {
        let p = self.control_dir().join("Device").join("SysInfoExtended");
        if !p.exists() {
            return Err(Error::NotFound(p.display().to_string()));
        }
        SysInfo::from_file(&p)
    }

    /// Ruta de la base binaria: iTunesCDB si existe, si no iTunesDB.
    pub fn itunesdb_path(&self) -> Result<PathBuf> {
        for name in ["iTunesCDB", "iTunesDB"] {
            let p = self.itunes_dir().join(name);
            if p.exists() {
                return Ok(p);
            }
        }
        Err(Error::NotFound("iTunesCDB / iTunesDB".into()))
    }

    pub fn database(&self) -> Result<Database> {
        Database::from_file(&self.itunesdb_path()?)
    }

    /// Bases SQLite presentes en `iTunes Library.itlp`.
    pub fn sqlite_dbs(&self) -> Result<Vec<SqliteDb>> {
        let dir = self.itlp_dir();
        if !dir.is_dir() {
            return Ok(vec![]);
        }
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "itdb"))
            .collect();
        paths.sort();
        paths.iter().map(|p| SqliteDb::inspect(p)).collect()
    }

    /// Lee `Locations.itdb.cbk` y comprueba sus SHA1 contra `Locations.itdb`.
    pub fn check_locations_cbk(&self) -> Result<(Cbk, CbkCheck)> {
        let dir = self.itlp_dir();
        let cbk = Cbk::parse(&std::fs::read(dir.join("Locations.itdb.cbk"))?, HASHAB_LEN)?;
        let check = cbk.check(&std::fs::read(dir.join("Locations.itdb"))?);
        Ok((cbk, check))
    }
}
