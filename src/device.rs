//! Punto de entrada: un iPod montado (o una copia de su carpeta `iPod_Control`).

use crate::cbk::{Cbk, CbkCheck};
use crate::hashab::{self, SIGNATURE_LEN};
use crate::itunesdb::{Database, HASHAB_LEN, MHBD_HASHAB_OFFSET};
use crate::library::SqliteDb;
use crate::sysinfo::SysInfo;
use crate::{Error, Result};
use std::path::{Path, PathBuf};

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

/// Resultado de comprobar las firmas hashAB de un iPod.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HashAbCheck {
    /// `Locations.itdb.cbk`: SHA1 de bloques + firma hashAB.
    pub cbk_ok: bool,
    /// Firma hashAB en la cabecera de iTunesCDB/iTunesDB.
    pub itunesdb_ok: bool,
}

pub struct Ipod {
    /// Raíz del dispositivo (la carpeta que contiene `iPod_Control`).
    pub root: PathBuf,
    /// En un lote: dónde va el audio y qué hay pendiente (ver `crate::batch`).
    pub(crate) staging: Option<std::sync::Arc<crate::batch::Staging>>,
}

impl Ipod {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        if !root.join("iPod_Control").is_dir() {
            return Err(Error::NotFound(format!("{}\\iPod_Control", root.display())));
        }
        Ok(Self { root, staging: None })
    }

    pub fn control_dir(&self) -> PathBuf {
        self.root.join("iPod_Control")
    }
    pub fn itunes_dir(&self) -> PathBuf {
        self.control_dir().join("iTunes")
    }
    pub fn artwork_dir(&self) -> PathBuf {
        self.control_dir().join("Artwork")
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

    /// UUID de 8 bytes para hashAB: los primeros 8 bytes del FireWireGUID (con ceros si es más corto).
    pub fn hashab_uuid(&self) -> Result<[u8; 8]> {
        let guid = self
            .sysinfo()?
            .firewire_guid
            .ok_or_else(|| Error::NotFound("FireWireGUID en SysInfoExtended".into()))?;
        let mut uuid = [0u8; 8];
        let n = guid.len().min(8);
        uuid[..n].copy_from_slice(&guid[..n]);
        Ok(uuid)
    }

    /// Comprueba las dos firmas hashAB: la del `.cbk` y la de la cabecera de iTunesCDB.
    pub fn verify_hashab(&self) -> Result<HashAbCheck> {
        let uuid = self.hashab_uuid()?;

        let (cbk, cbk_sha1) = self.check_locations_cbk()?;
        let sig: [u8; SIGNATURE_LEN] = cbk.signature.as_slice().try_into().unwrap();
        let cbk_ok = cbk_sha1.sha1_parts_ok() && hashab::verify(&sig, &cbk.final_sha1, &uuid);

        let file = std::fs::read(self.itunesdb_path()?)?;
        let itunesdb_ok = match (file.get(MHBD_HASHAB_OFFSET..MHBD_HASHAB_OFFSET + SIGNATURE_LEN), hashab::itunesdb_sha1(&file)) {
            (Some(sig), Some(sha1)) => hashab::verify(sig.try_into().unwrap(), &sha1, &uuid),
            _ => false,
        };
        Ok(HashAbCheck { cbk_ok, itunesdb_ok })
    }

    /// Copia la base de datos de este iPod a `dst` (carpeta nueva o vacía) y la reescribe allí:
    /// regenera iTunesCDB (comprimida y firmada) y `Locations.itdb.cbk`.
    ///
    /// Copia `iPod_Control/iTunes`, `iPod_Control/Artwork` y `Device/SysInfoExtended`;
    /// los archivos de música no se copian. **Nunca escribe en el origen.**
    pub fn rewrite_copy(&self, dst: &Path, rnd: &[u8; 23]) -> Result<Ipod> {
        if dst.exists() && std::fs::read_dir(dst)?.next().is_some() {
            return Err(Error::Format(format!("{} ya existe y no está vacía", dst.display())));
        }
        let uuid = self.hashab_uuid()?;

        copy_dir(&self.itunes_dir(), &dst.join("iPod_Control").join("iTunes"))?;
        if self.artwork_dir().is_dir() {
            copy_dir(&self.artwork_dir(), &dst.join("iPod_Control").join("Artwork"))?;
        }
        let dev = dst.join("iPod_Control").join("Device");
        std::fs::create_dir_all(&dev)?;
        std::fs::copy(self.control_dir().join("Device").join("SysInfoExtended"), dev.join("SysInfoExtended"))?;

        let copy = Ipod::open(dst)?;
        let db_path = copy.itunesdb_path()?;
        let db = crate::writer::DbFile::parse(&std::fs::read(&db_path)?)?;
        let file = db.to_file(Some(crate::writer::HashAbKey { uuid: &uuid, rnd }))?;
        std::fs::write(&db_path, file)?;

        let itlp = copy.itlp_dir();
        let loc = std::fs::read(itlp.join("Locations.itdb"))?;
        std::fs::write(itlp.join("Locations.itdb.cbk"), crate::cbk::build_hashab(&loc, &uuid, rnd))?;
        Ok(copy)
    }

    /// Lee `Locations.itdb.cbk` y comprueba sus SHA1 contra `Locations.itdb`.
    pub fn check_locations_cbk(&self) -> Result<(Cbk, CbkCheck)> {
        let dir = self.itlp_dir();
        let cbk = Cbk::parse(&std::fs::read(dir.join("Locations.itdb.cbk"))?, HASHAB_LEN)?;
        let check = cbk.check(&std::fs::read(dir.join("Locations.itdb"))?);
        Ok((cbk, check))
    }
}
