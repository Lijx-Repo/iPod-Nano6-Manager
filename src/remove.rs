//! Borrar canciones de un iPod nano 6G (iTunesCDB + bases SQLite + portada + audio).
//!
//! Además de la canción se quitan, si se quedan sin uso: su álbum (mhia / album),
//! su artista de álbum (mhii / artist), su artista de pista, compositor y género,
//! y su imagen de portada (compactando los .ithmb).

use crate::add::{child_text, dataset_list, hu32, hu64, set_u64};
use crate::artwork::ArtworkDb;
use crate::itunesdb::Track;
use crate::writer::{DbFile, HashAbKey};
use crate::{cbk, fmt_err, Error, Ipod, Result};
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Debug, Clone, Default)]
pub struct RemovedTrack {
    pub id: u32,
    pub pid: i64,
    pub title: Option<String>,
    /// Ruta del audio borrado, relativa a `iPod_Control/Music` (p. ej. `F01/ABCD.mp3`).
    pub location: Option<String>,
    pub album_removed: bool,
    pub artist_removed: bool,
    /// Imagen de portada quitada (porque ninguna otra canción la usaba).
    pub artwork_removed: Option<u32>,
}

const MUSIC_PREFIX: &str = ":iPod_Control:Music:";

impl Ipod {
    /// Busca canciones por id (número exacto) o por título (contiene, sin distinguir mayúsculas).
    pub fn find_tracks(&self, query: &str) -> Result<Vec<Track>> {
        let db = self.database()?;
        if let Ok(id) = query.trim().parse::<u32>() {
            return Ok(db.tracks.into_iter().filter(|t| t.id == id).collect());
        }
        let q = query.to_lowercase();
        Ok(db
            .tracks
            .into_iter()
            .filter(|t| t.title().is_some_and(|s| s.to_lowercase().contains(&q)))
            .collect())
    }

    /// Borra la canción con este `dbid` (= `item.pid`).
    pub fn remove_track(&self, dbid: u64, rnd: &[u8; 23]) -> Result<RemovedTrack> {
        let uuid = self.hashab_uuid()?;
        let db_path = self.itunesdb_path()?;
        let mut db = DbFile::parse(&std::fs::read(&db_path)?)?;

        // --- mhit ---
        let tracks = dataset_list(&mut db, 1).ok_or_else(|| Error::Format("no hay lista de canciones".into()))?;
        let pos = tracks
            .iter()
            .position(|t| hu64(t, 0x70) == dbid)
            .ok_or_else(|| Error::NotFound(format!("canción con dbid {dbid:#x}")))?;
        let mhit = tracks.remove(pos);
        let id = hu32(&mhit, 0x10);
        let (album_id, artist_id, art_id) = (hu32(&mhit, 0x120), hu32(&mhit, 0x1E0), hu32(&mhit, 0x160));
        let ipod_path = child_text(&mhit, 2);
        let location = match ipod_path.as_deref() {
            Some(p) if p.starts_with(MUSIC_PREFIX) && !p.contains("..") => Some(p[MUSIC_PREFIX.len()..].replace(':', "/")),
            Some(p) => return fmt_err(format!("ruta de audio inesperada, no se borra nada: {p}")),
            None => None,
        };
        let remaining: Vec<(u32, u32, u32, u64)> =
            tracks.iter().map(|t| (hu32(t, 0x120), hu32(t, 0x1E0), hu32(t, 0x160), hu64(t, 0x70))).collect();
        let mut out = RemovedTrack {
            id,
            pid: dbid as i64,
            title: child_text(&mhit, 1),
            location: location.clone(),
            ..Default::default()
        };

        // --- elementos de listas (mhip) que apuntan a la canción ---
        for kind in [2, 3, 5] {
            if let Some(lists) = dataset_list(&mut db, kind) {
                for pl in lists.iter_mut() {
                    if let Some(ch) = pl.children_mut() {
                        ch.retain(|c| !(&c.tag == b"mhip" && hu32(c, 0x18) == id));
                    }
                }
            }
        }

        // --- álbum y artista de álbum sin uso ---
        (out.album_removed, out.artist_removed) = drop_unused_album_artist(&mut db, album_id, artist_id, dbid);

        // --- portada ---
        let artdb_path = self.artwork_dir().join("ArtworkDB");
        let mut art: Option<ArtworkDb> = None;
        if art_id != 0 && artdb_path.exists() {
            let mut a = ArtworkDb::parse(&std::fs::read(&artdb_path)?)?;
            let users: Vec<u64> = remaining.iter().filter(|r| r.2 == art_id).map(|r| r.3).collect();
            if release_artwork(&mut a, &self.artwork_dir(), art_id, dbid, &users)? {
                out.artwork_removed = Some(art_id);
            }
            art = Some(a);
        }

        // --- SQLite, ArtworkDB, iTunesCDB y firmas ---
        self.remove_track_sqlite(dbid as i64)?;
        if let Some(a) = &art {
            std::fs::write(&artdb_path, a.to_bytes())?;
        }
        std::fs::write(&db_path, db.to_file(Some(HashAbKey { uuid: &uuid, rnd }))?)?;
        let itlp = self.itlp_dir();
        let loc = std::fs::read(itlp.join("Locations.itdb"))?;
        std::fs::write(itlp.join("Locations.itdb.cbk"), cbk::build_hashab(&loc, &uuid, rnd))?;

        // --- audio (lo último: si algo falla antes, el archivo sigue ahí) ---
        if let Some(rel) = &location {
            let path = self.control_dir().join("Music").join(rel);
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(out)
    }

    fn remove_track_sqlite(&self, pid: i64) -> Result<()> {
        let itlp = self.itlp_dir();

        let loc = Connection::open(itlp.join("Locations.itdb"))?;
        let size: i64 = loc
            .query_row("SELECT file_size FROM location WHERE item_pid = ?", [pid], |r| r.get(0))
            .optional()?
            .unwrap_or(0);

        let mut lib = Connection::open(itlp.join("Library.itdb"))?;
        let tx = lib.transaction()?;
        let row: Option<(i64, i64, i64, i64, i64)> = tx
            .query_row(
                "SELECT COALESCE(album_pid,0), COALESCE(artist_pid,0), COALESCE(track_artist_pid,0), COALESCE(composer_pid,0), COALESCE(genre_id,0)
                 FROM item WHERE pid = ?",
                [pid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((album, artist, track_artist, composer, genre)) = row else {
            return fmt_err(format!("la canción {pid} no está en Library.itdb"));
        };
        tx.execute("DELETE FROM item WHERE pid = ?", [pid])?;
        for t in ["avformat_info", "item_to_container", "store_info", "podcast_info", "video_info", "video_characteristics", "container_seed"] {
            tx.execute(&format!("DELETE FROM {t} WHERE item_pid = ?"), [pid])?;
        }
        cleanup_entities(
            &tx,
            &Refs { album, artist, track_artist, composer, genre },
            pid,
        )?;
        tx.execute("UPDATE track_size_calc SET size = MAX(size - ?, 0) WHERE kind = 'audio'", [size])?;
        tx.commit()?;
        drop(lib);

        loc.execute("DELETE FROM location WHERE item_pid = ?", [pid])?;
        drop(loc);
        let dynamic = Connection::open(itlp.join("Dynamic.itdb"))?;
        dynamic.execute("DELETE FROM item_stats WHERE item_pid = ?", [pid])?;
        dynamic.execute("DELETE FROM rental_info WHERE item_pid = ?", [pid])?;
        drop(dynamic);
        let extras = Connection::open(itlp.join("Extras.itdb"))?;
        extras.execute("DELETE FROM lyrics WHERE item_pid = ?", [pid])?;
        extras.execute("DELETE FROM chapter WHERE item_pid = ?", [pid])?;
        Ok(())
    }
}

/// Quita de iTunesCDB el álbum (mhia) y el artista de álbum (mhii) si ya ninguna canción los
/// usa. Si el álbum sigue en uso y su canción de portada (mhia 0x20) era `gone_dbid`, pasa a
/// otra canción del álbum. Devuelve (álbum quitado, artista quitado).
pub(crate) fn drop_unused_album_artist(db: &mut DbFile, album_id: u32, artist_id: u32, gone_dbid: u64) -> (bool, bool) {
    let tracks: Vec<(u32, u32, u64)> = db
        .datasets
        .iter()
        .filter(|d| d.header_u32(12) == Some(1))
        .flat_map(|d| d.children().iter().flat_map(|l| l.children()))
        .filter(|t| &t.tag == b"mhit")
        .map(|t| (hu32(t, 0x120), hu32(t, 0x1E0), hu64(t, 0x70)))
        .collect();
    let (mut album_removed, mut artist_removed) = (false, false);
    if album_id != 0 {
        if let Some(l) = dataset_list(db, 4) {
            match tracks.iter().find(|t| t.0 == album_id && t.2 != gone_dbid) {
                None => {
                    let n = l.len();
                    l.retain(|a| hu32(a, 0x10) != album_id);
                    album_removed = l.len() < n;
                }
                Some(other) => {
                    for a in l.iter_mut().filter(|a| hu32(a, 0x10) == album_id && hu64(a, 0x20) == gone_dbid) {
                        set_u64(a, 0x20, other.2);
                    }
                }
            }
        }
    }
    if artist_id != 0 && !tracks.iter().any(|t| t.1 == artist_id && t.2 != gone_dbid) {
        if let Some(l) = dataset_list(db, 8) {
            let n = l.len();
            l.retain(|a| hu32(a, 0x10) != artist_id);
            artist_removed = l.len() < n;
        }
    }
    (album_removed, artist_removed)
}

/// Suelta la imagen `art_id` de la canción `dbid`: si ninguna otra la usa (`users` vacío) se
/// quita y se compactan los .ithmb; si sigue en uso y `dbid` era su canción de referencia,
/// pasa a otra. Devuelve true si se ha quitado. No guarda ArtworkDB.
pub(crate) fn release_artwork(art: &mut ArtworkDb, artwork_dir: &std::path::Path, art_id: u32, dbid: u64, users: &[u64]) -> Result<bool> {
    let users: Vec<u64> = users.iter().copied().filter(|&u| u != dbid).collect();
    if users.is_empty() {
        if art.images().iter().any(|m| m.header_u32(0x10) == Some(art_id)) {
            art.remove_image(artwork_dir, art_id)?;
            return Ok(true);
        }
    } else if art.image_owner(art_id) == Some(dbid) {
        art.set_image_owner(art_id, users[0]);
    }
    Ok(false)
}

/// Referencias de una canción a las entidades de Library.itdb (0 = ninguna).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Refs {
    pub album: i64,
    pub artist: i64,
    pub track_artist: i64,
    pub composer: i64,
    pub genre: i64,
}

/// Tras quitar o cambiar las referencias de la canción `gone_pid`: borra de Library.itdb las
/// entidades de `old` que ya no usa ninguna canción (cerrando el hueco de genre_order) y
/// recuenta el álbum; si su canción de portada era `gone_pid` y ya no está en él, pasa a otra.
pub(crate) fn cleanup_entities(tx: &Connection, old: &Refs, gone_pid: i64) -> Result<()> {
    let count = |col: &str, v: i64| -> rusqlite::Result<i64> {
        tx.query_row(&format!("SELECT COUNT(*) FROM item WHERE {col} = ?"), [v], |r| r.get(0))
    };
    if old.album != 0 {
        let n = count("album_pid", old.album)?;
        if n == 0 {
            tx.execute("DELETE FROM album WHERE pid = ?", [old.album])?;
        } else {
            tx.execute("UPDATE album SET item_count = ? WHERE pid = ?", params![n, old.album])?;
            tx.execute(
                "UPDATE album SET artwork_item_pid = (SELECT pid FROM item WHERE album_pid = ?1 ORDER BY physical_order LIMIT 1)
                 WHERE pid = ?1 AND artwork_item_pid = ?2
                   AND NOT EXISTS (SELECT 1 FROM item WHERE pid = ?2 AND album_pid = ?1)",
                params![old.album, gone_pid],
            )?;
        }
    }
    if old.artist != 0 && count("artist_pid", old.artist)? == 0 {
        tx.execute("DELETE FROM artist WHERE pid = ?", [old.artist])?;
    }
    if old.track_artist != 0 && count("track_artist_pid", old.track_artist)? == 0 {
        tx.execute("DELETE FROM track_artist WHERE pid = ?", [old.track_artist])?;
    }
    if old.composer != 0 && count("composer_pid", old.composer)? == 0 {
        tx.execute("DELETE FROM composer WHERE pid = ?", [old.composer])?;
    }
    if old.genre != 0 && count("genre_id", old.genre)? == 0 {
        // genre_map.genre_order es una posición correlativa: se cierra el hueco.
        let g: i64 = tx.query_row("SELECT genre_order FROM genre_map WHERE id = ?", [old.genre], |r| r.get(0))?;
        tx.execute("DELETE FROM genre_map WHERE id = ?", [old.genre])?;
        tx.execute("UPDATE genre_map SET genre_order = genre_order - 1 WHERE genre_order > ?", [g])?;
        tx.execute("UPDATE item SET genre_order = genre_order - 100 WHERE genre_order > ?", [g * 100])?;
    }
    Ok(())
}
