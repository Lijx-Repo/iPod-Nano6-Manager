//! Bases SQLite de `iTunes Library.itlp` (Library.itdb, Locations.itdb, …).
//!
//! Se abren en modo sólo lectura. Por ahora se expone una vista genérica
//! (tablas, columnas y número de filas) para poder contrastarla con iTunesCDB.

use crate::Result;
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct TableInfo {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: i64,
}

#[derive(Debug, Clone)]
pub struct SqliteDb {
    pub path: PathBuf,
    pub tables: Vec<TableInfo>,
}

impl SqliteDb {
    pub fn open_readonly(path: &Path) -> Result<Connection> {
        Ok(Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?)
    }

    pub fn inspect(path: &Path) -> Result<Self> {
        let conn = Self::open_readonly(path)?;
        let names: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut tables = Vec::new();
        for name in names {
            let q = quote_ident(&name);
            let columns: Vec<String> = conn
                .prepare(&format!("PRAGMA table_info({q})"))?
                .query_map([], |r| r.get(1))?
                .collect::<rusqlite::Result<_>>()?;
            let rows: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {q}"), [], |r| r.get(0))?;
            tables.push(TableInfo { name, columns, rows });
        }
        Ok(Self { path: path.to_owned(), tables })
    }

    pub fn table(&self, name: &str) -> Option<&TableInfo> {
        self.tables.iter().find(|t| t.name == name)
    }
}

fn quote_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
