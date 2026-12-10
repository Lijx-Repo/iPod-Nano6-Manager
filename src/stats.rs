//! Valoraciones y reproducciones.
//!
//! Al escuchar, el iPod solo actualiza `Dynamic.itdb` (tabla `item_stats`): reproducciones,
//! saltos y fechas. iTunesCDB se queda con los valores de la última vez que se escribió. Por
//! eso aquí se lee de `item_stats` y, al escribir, se actualizan las dos bases.
//!
//! `play_count_user_original` es el número de reproducciones en el último "sincronizado":
//! la diferencia con `play_count_user` son las reproducciones nuevas hechas en el iPod
//! (`new_plays`). `mark_stats_synced` las da por recogidas, como hace iTunes.

use crate::add::{dataset_list, hu64, set_u32, set_u8, CF_EPOCH};
use crate::writer::{DbFile, HashAbKey};
use crate::{Error, Ipod, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;

/// Valoración y reproducciones de una canción (tal como las lleva el iPod).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrackStats {
    /// 0-100, 20 por estrella.
    pub rating: u8,
    pub play_count: u32,
    pub skip_count: u32,
    /// Segundos Unix (UTC). `None` si no se ha reproducido o saltado nunca.
    pub last_played: Option<i64>,
    pub last_skipped: Option<i64>,
    /// Reproducciones y saltos hechos en el iPod desde el último `mark_stats_synced`.
    pub new_plays: u32,
    pub new_skips: u32,
}

const COLS: &str = "item_pid, COALESCE(user_rating,0), COALESCE(play_count_user,0), COALESCE(skip_count_user,0), \
    COALESCE(date_played,0), COALESCE(date_skipped,0), COALESCE(play_count_user_original,0), COALESCE(skip_count_user_original,0)";

fn row(r: &rusqlite::Row) -> rusqlite::Result<(u64, TrackStats)> {
    let n = |i: usize| -> rusqlite::Result<i64> { r.get::<_, i64>(i).map(|v| v.max(0)) };
    let date = |i: usize| -> rusqlite::Result<Option<i64>> { r.get::<_, i64>(i).map(|v| (v != 0).then_some(v + CF_EPOCH)) };
    let (plays, skips) = (n(2)?, n(3)?);
    Ok((
        r.get::<_, i64>(0)? as u64,
        TrackStats {
            rating: n(1)?.min(100) as u8,
            play_count: plays as u32,
            skip_count: skips as u32,
            last_played: date(4)?,
            last_skipped: date(5)?,
            new_plays: (plays - n(6)?).max(0) as u32,
            new_skips: (skips - n(7)?).max(0) as u32,
        },
    ))
}

impl Ipod {
    fn dynamic_db(&self) -> Result<Connection> {
        Ok(Connection::open(self.itlp_dir().join("Dynamic.itdb"))?)
    }

    /// Valoración y reproducciones de todas las canciones, por dbid.
    pub fn stats(&self) -> Result<HashMap<u64, TrackStats>> {
        let c = self.dynamic_db()?;
        let mut s = c.prepare(&format!("SELECT {COLS} FROM item_stats"))?;
        let v = s.query_map([], row)?.collect::<rusqlite::Result<HashMap<_, _>>>()?;
        Ok(v)
    }

    /// Valoración y reproducciones de una canción.
    pub fn track_stats(&self, dbid: u64) -> Result<TrackStats> {
        self.ensure_track(dbid)?;
        let c = self.dynamic_db()?;
        Ok(c.query_row(&format!("SELECT {COLS} FROM item_stats WHERE item_pid = ?"), [dbid as i64], row)
            .optional()?
            .map(|r| r.1)
            .unwrap_or_default())
    }

    /// Pone la valoración (0-100 en pasos de 20: 0 = sin valorar, 100 = cinco estrellas).
    pub fn set_rating(&self, dbid: u64, rating: u8, rnd: &[u8; 23]) -> Result<()> {
        if rating > 100 || rating % 20 != 0 {
            return Err(Error::Format(format!("valoración {rating}: debe ser 0, 20, 40, 60, 80 o 100")));
        }
        self.update_track(dbid, rnd, |t| set_u8(t, 0x1F, rating), |c| {
            c.execute(
                "UPDATE item_stats SET user_rating = ?1, user_rating_common = ?1 WHERE item_pid = ?2",
                params![rating, dbid as i64],
            )?;
            Ok(())
        })
    }

    /// Fija las reproducciones y los saltos (p. ej. los de la biblioteca del PC, o 0 para
    /// reiniciarlos). Pasan a ser la referencia: `new_plays` y `new_skips` quedan a 0.
    pub fn set_play_counts(&self, dbid: u64, plays: u32, skips: u32, rnd: &[u8; 23]) -> Result<()> {
        self.update_track(
            dbid,
            rnd,
            |t| {
                set_u32(t, 0x50, plays);
                set_u32(t, 0x98, skips);
                if plays == 0 {
                    set_u32(t, 0x58, 0);
                }
            },
            |c| {
                c.execute(
                    "UPDATE item_stats SET play_count_user = ?1, play_count_recent = ?1, play_count_user_original = ?1,
                        skip_count_user = ?2, skip_count_recent = ?2, skip_count_user_original = ?2,
                        has_been_played = (?1 > 0),
                        date_played = CASE WHEN ?1 = 0 THEN 0 ELSE date_played END,
                        date_skipped = CASE WHEN ?2 = 0 THEN 0 ELSE date_skipped END
                     WHERE item_pid = ?3",
                    params![plays, skips, dbid as i64],
                )?;
                Ok(())
            },
        )
    }

    /// Da por recogidas las reproducciones y saltos nuevos de todas las canciones (como
    /// iTunes al sincronizar). Devuelve cuántas canciones tenían alguno.
    pub fn mark_stats_synced(&self) -> Result<usize> {
        let c = self.dynamic_db()?;
        let n = c.execute(
            "UPDATE item_stats SET play_count_user_original = play_count_user, skip_count_user_original = skip_count_user
             WHERE COALESCE(play_count_user_original,0) != COALESCE(play_count_user,0)
                OR COALESCE(skip_count_user_original,0) != COALESCE(skip_count_user,0)",
            [],
        )?;
        Ok(n)
    }

    fn ensure_track(&self, dbid: u64) -> Result<()> {
        if self.database()?.tracks.iter().any(|t| t.dbid == dbid) {
            Ok(())
        } else {
            Err(Error::NotFound(format!("canción con dbid {dbid:#x}")))
        }
    }

    /// Cambia el mhit de `dbid` y su fila de `item_stats` (creándola si falta).
    fn update_track(
        &self,
        dbid: u64,
        rnd: &[u8; 23],
        mhit: impl FnOnce(&mut crate::tree::Chunk),
        sql: impl FnOnce(&rusqlite::Transaction) -> Result<()>,
    ) -> Result<()> {
        let uuid = self.hashab_uuid()?;
        let path = self.itunesdb_path()?;
        let mut db = DbFile::parse(&std::fs::read(&path)?)?;
        let t = dataset_list(&mut db, 1)
            .and_then(|l| l.iter_mut().find(|t| hu64(t, 0x70) == dbid))
            .ok_or_else(|| Error::NotFound(format!("canción con dbid {dbid:#x}")))?;
        mhit(t);
        let mut c = self.dynamic_db()?;
        let tx = c.transaction()?;
        tx.execute("INSERT OR IGNORE INTO item_stats (item_pid) VALUES (?)", [dbid as i64])?;
        sql(&tx)?;
        tx.commit()?;
        std::fs::write(&path, db.to_file(Some(HashAbKey { uuid: &uuid, rnd }))?)?;
        Ok(())
    }
}
