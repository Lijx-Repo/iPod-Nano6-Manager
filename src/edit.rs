//! Editar los datos de una canción que ya está en el iPod: textos, números y portada.
//!
//! Se conserva todo lo demás (archivo, reproducciones, valoración, listas). Si cambia el
//! álbum, el artista, el compositor o el género, se usan o crean los nuevos igual que al
//! añadir una canción, y los antiguos se quitan si se quedan sin canciones.

use crate::add::{
    child_text, dataset_list, entity, find_or_create_album_artist, genre, hu32, hu64, mhod_string, mhod_type, now_unix,
    order_for_item_title, random_u64, set_media_kind_mhit, set_media_kind_sql, set_u32, set_u8, sql_album_artist, CF_EPOCH,
    ENT_COMPOSER, ENT_TRACK_ARTIST,
};
use crate::artwork::ArtworkDb;
use crate::audio::MediaKind;
use crate::playlist::scan_ids;
use crate::remove::{cleanup_entities, drop_unused_album_artist, release_artwork, Refs};
use crate::tree::Chunk;
use crate::writer::{DbFile, HashAbKey};
use crate::{fmt_err, Error, Ipod, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashSet;

/// Cambios a aplicar. `None` deja el campo como está; en los textos opcionales,
/// `Some(None)` (o `Some(Some(""))`) lo borra.
#[derive(Debug, Clone, Default)]
pub struct TrackEdit {
    pub title: Option<String>,
    pub artist: Option<Option<String>>,
    pub album: Option<Option<String>>,
    pub album_artist: Option<Option<String>>,
    pub genre: Option<Option<String>>,
    pub composer: Option<Option<String>>,
    pub comment: Option<Option<String>>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub track_count: Option<u32>,
    pub disc_number: Option<u32>,
    pub disc_count: Option<u32>,
    /// `Some(Some(imagen))`: nueva portada (JPEG/PNG); `Some(None)`: quitar la portada.
    pub artwork: Option<Option<Vec<u8>>>,
    /// Pasarla a música, audiolibro o podcast.
    pub media_kind: Option<MediaKind>,
}

/// Datos editables de una canción.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackTags {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Artista del álbum tal como está guardado (mhod 22); si falta, se usa el de la pista.
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub comment: Option<String>,
    pub year: u32,
    pub track_number: u32,
    pub track_count: u32,
    pub disc_number: u32,
    pub disc_count: u32,
    pub media_kind: MediaKind,
}

impl TrackTags {
    fn from_mhit(t: &Chunk) -> Self {
        TrackTags {
            title: child_text(t, 1).unwrap_or_default(),
            artist: child_text(t, 4),
            album: child_text(t, 3),
            album_artist: child_text(t, 22),
            genre: child_text(t, 5),
            composer: child_text(t, 12),
            comment: child_text(t, 8),
            year: hu32(t, 0x34),
            track_number: hu32(t, 0x2C),
            track_count: hu32(t, 0x30),
            disc_number: hu32(t, 0x5C),
            disc_count: hu32(t, 0x60),
            media_kind: MediaKind::from_code(hu32(t, 0xD0)).unwrap_or_default(),
        }
    }

    fn apply(&self, e: &TrackEdit) -> Self {
        let txt = |cur: &Option<String>, new: &Option<Option<String>>| match new {
            None => cur.clone(),
            Some(v) => v.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned),
        };
        TrackTags {
            title: e.title.as_deref().map(|s| s.trim().to_owned()).unwrap_or_else(|| self.title.clone()),
            artist: txt(&self.artist, &e.artist),
            album: txt(&self.album, &e.album),
            album_artist: txt(&self.album_artist, &e.album_artist),
            genre: txt(&self.genre, &e.genre),
            composer: txt(&self.composer, &e.composer),
            comment: txt(&self.comment, &e.comment),
            year: e.year.unwrap_or(self.year),
            track_number: e.track_number.unwrap_or(self.track_number),
            track_count: e.track_count.unwrap_or(self.track_count),
            disc_number: e.disc_number.unwrap_or(self.disc_number),
            disc_count: e.disc_count.unwrap_or(self.disc_count),
            media_kind: e.media_kind.unwrap_or(self.media_kind),
        }
    }

    /// Artista del álbum efectivo: el del álbum o, si no hay, el de la pista.
    pub fn effective_album_artist(&self) -> &str {
        self.album_artist.as_deref().or(self.artist.as_deref()).unwrap_or("")
    }
}

/// Resultado de una edición.
#[derive(Debug, Clone, Default)]
pub struct EditedTrack {
    pub before: TrackTags,
    pub after: TrackTags,
    /// Nueva portada: (id de imagen, reutilizada).
    pub artwork: Option<(u32, bool)>,
    /// Imagen quitada porque ya no la usaba ninguna canción.
    pub artwork_removed: Option<u32>,
    pub album_removed: bool,
    pub artist_removed: bool,
}

/// Sustituye, añade o quita (con `None` o texto vacío) el mhod de texto `kind` de un mhit.
fn set_text(t: &mut Chunk, kind: u32, v: Option<&str>) {
    let ch = t.children_mut().expect("mhit con hijos");
    let pos = ch.iter().position(|c| &c.tag == b"mhod" && mhod_type(c) == kind);
    match (pos, v.filter(|s| !s.is_empty())) {
        (Some(i), Some(s)) => ch[i] = mhod_string(kind, s),
        (Some(i), None) => {
            ch.remove(i);
        }
        (None, Some(s)) => ch.push(mhod_string(kind, s)),
        (None, None) => {}
    }
}

impl Ipod {
    /// Datos editables actuales de una canción.
    pub fn track_tags(&self, dbid: u64) -> Result<TrackTags> {
        let mut db = DbFile::parse(&std::fs::read(self.itunesdb_path()?)?)?;
        let tracks = dataset_list(&mut db, 1).ok_or_else(|| Error::Format("no hay lista de canciones".into()))?;
        let t = tracks
            .iter()
            .find(|t| hu64(t, 0x70) == dbid)
            .ok_or_else(|| Error::NotFound(format!("canción con dbid {dbid:#x}")))?;
        Ok(TrackTags::from_mhit(t))
    }

    /// Cambia los datos de la canción con este `dbid` (= `item.pid`).
    pub fn edit_track(&self, dbid: u64, edit: &TrackEdit, rnd: &[u8; 23]) -> Result<EditedTrack> {
        let uuid = self.hashab_uuid()?;
        let db_path = self.itunesdb_path()?;
        let mut db = DbFile::parse(&std::fs::read(&db_path)?)?;
        let now = now_unix();

        let tracks = dataset_list(&mut db, 1).ok_or_else(|| Error::Format("no hay lista de canciones".into()))?;
        let idx = tracks
            .iter()
            .position(|t| hu64(t, 0x70) == dbid)
            .ok_or_else(|| Error::NotFound(format!("canción con dbid {dbid:#x}")))?;
        let before = TrackTags::from_mhit(&tracks[idx]);
        let (old_album_id, old_artist_id, old_art) = (hu32(&tracks[idx], 0x120), hu32(&tracks[idx], 0x1E0), hu32(&tracks[idx], 0x160));
        let after = before.apply(edit);
        if after.title.is_empty() {
            return fmt_err("el título no puede quedar vacío");
        }
        let mut out = EditedTrack { before: before.clone(), after: after.clone(), ..Default::default() };
        if after == before && edit.artwork.is_none() {
            return Ok(out); // nada que cambiar
        }

        // --- álbum y artista de álbum ---
        let is_podcast = |k: MediaKind| k == MediaKind::Podcast;
        // Pasar a podcast o dejar de serlo también cambia de álbum (ver find_or_create_album_artist).
        let mut album_changed = after.album != before.album
            || after.effective_album_artist() != before.effective_album_artist()
            || is_podcast(after.media_kind) != is_podcast(before.media_kind);
        let (mut album_id, mut artist_id) = (old_album_id, old_artist_id);
        let mut aa = None;
        if album_changed {
            let (mut next_id, _) = scan_ids(&db);
            let mut used: HashSet<u64> = HashSet::new();
            for sd in &db.datasets {
                for l in sd.children() {
                    for it in l.children() {
                        match &it.tag {
                            b"mhit" => {
                                used.insert(hu64(it, 0x70));
                            }
                            b"mhia" | b"mhii" => {
                                used.insert(hu64(it, 0x14));
                            }
                            _ => {}
                        }
                    }
                }
            }
            let r = find_or_create_album_artist(
                &mut db,
                after.album.as_deref().unwrap_or(""),
                after.effective_album_artist(),
                is_podcast(after.media_kind),
                dbid,
                &mut || {
                    next_id += 1;
                    next_id
                },
                &mut || loop {
                    let v = random_u64() & 0x7FFF_FFFF_FFFF_FFFF; // positivo en SQLite
                    if v != 0 && used.insert(v) {
                        break v;
                    }
                },
            )?;
            album_id = r.album.map(|a| a.0).unwrap_or(0);
            artist_id = r.artist.map(|a| a.0).unwrap_or(0);
            if album_id == old_album_id && artist_id == old_artist_id {
                // Sigue en el mismo álbum (p. ej. era la única pista y cambió de tipo).
                album_changed = false;
            } else {
                aa = Some(r);
            }
        }

        // --- portada ---
        let artdb_path = self.artwork_dir().join("ArtworkDB");
        let mut art: Option<ArtworkDb> = None;
        let mut new_art: Option<(u32, u32)> = None; // (id, tamaño original)
        if let Some(change) = &edit.artwork {
            if !artdb_path.exists() {
                if change.is_some() {
                    return fmt_err("este iPod no tiene ArtworkDB: no se puede poner portada");
                }
            } else {
                let mut a = ArtworkDb::parse(&std::fs::read(&artdb_path)?)?;
                let all: Vec<(u64, u32, Option<String>)> = dataset_list(&mut db, 1)
                    .unwrap()
                    .iter()
                    .map(|t| (hu64(t, 0x70), hu32(t, 0x160), child_text(t, 3)))
                    .collect();
                if let Some(src) = change {
                    let prefer: Vec<u32> = all
                        .iter()
                        .filter(|t| t.0 != dbid && after.album.is_some() && t.2 == after.album && t.1 != 0)
                        .map(|t| t.1)
                        .collect();
                    let (id, reused) = match a.find_existing(&self.artwork_dir(), src, &prefer)? {
                        Some(id) => (id, true),
                        None => (a.add_image(&self.artwork_dir(), dbid, src)?, false),
                    };
                    new_art = Some((id, src.len() as u32));
                    out.artwork = Some((id, reused));
                }
                if old_art != 0 && new_art.map(|n| n.0) != Some(old_art) {
                    let users: Vec<u64> = all.iter().filter(|t| t.1 == old_art).map(|t| t.0).collect();
                    if release_artwork(&mut a, &self.artwork_dir(), old_art, dbid, &users)? {
                        out.artwork_removed = Some(old_art);
                    }
                }
                art = Some(a);
            }
        }

        // --- mhit ---
        {
            let t = &mut dataset_list(&mut db, 1).unwrap()[idx];
            set_text(t, 1, Some(&after.title));
            set_text(t, 4, after.artist.as_deref());
            set_text(t, 3, after.album.as_deref());
            set_text(t, 5, after.genre.as_deref());
            set_text(t, 8, after.comment.as_deref());
            set_text(t, 12, after.composer.as_deref());
            set_text(t, 22, Some(after.effective_album_artist()));
            for (off, v) in [
                (0x2C, after.track_number),
                (0x30, after.track_count),
                (0x34, after.year),
                (0x5C, after.disc_number),
                (0x60, after.disc_count),
                (0x120, album_id),
                (0x1E0, artist_id),
            ] {
                set_u32(t, off, v);
            }
            if after.media_kind != before.media_kind {
                set_media_kind_mhit(t, after.media_kind);
            }
            if edit.artwork.is_some() {
                match new_art {
                    Some((id, len)) => {
                        t.header[0x7C..0x7E].copy_from_slice(&1u16.to_le_bytes());
                        set_u32(t, 0x80, len);
                        set_u8(t, 0xA4, 1);
                        set_u32(t, 0x160, id);
                    }
                    None => {
                        t.header[0x7C..0x7E].copy_from_slice(&0u16.to_le_bytes());
                        set_u32(t, 0x80, 0);
                        set_u8(t, 0xA4, 2);
                        set_u32(t, 0x160, 0);
                    }
                }
            }
        }
        if album_changed {
            let old_album = if album_id != old_album_id { old_album_id } else { 0 };
            let old_artist = if artist_id != old_artist_id { old_artist_id } else { 0 };
            (out.album_removed, out.artist_removed) = drop_unused_album_artist(&mut db, old_album, old_artist, dbid);
        }

        // --- Library.itdb ---
        let mut lib = Connection::open(self.itlp_dir().join("Library.itdb"))?;
        let tx = lib.transaction()?;
        let pid = dbid as i64;
        let old: Refs = tx
            .query_row(
                "SELECT COALESCE(album_pid,0), COALESCE(artist_pid,0), COALESCE(track_artist_pid,0), COALESCE(composer_pid,0), COALESCE(genre_id,0)
                 FROM item WHERE pid = ?",
                [pid],
                |r| Ok(Refs { album: r.get(0)?, artist: r.get(1)?, track_artist: r.get(2)?, composer: r.get(3)?, genre: r.get(4)? }),
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("la canción {pid} en Library.itdb")))?;
        let mut gone = Refs::default();

        if after.title != before.title {
            let order = order_for_item_title(&tx, &after.title)?;
            tx.execute(
                "UPDATE item SET title = ?1, sort_title = ?1, title_order = ?2 WHERE pid = ?3",
                params![after.title, order, pid],
            )?;
        }
        if after.artist != before.artist {
            let (ta, order) = match after.artist.as_deref() {
                None => (0, 0),
                Some(name) => entity(&tx, &ENT_TRACK_ARTIST, name, |tx, pid, order| {
                    tx.execute(
                        "INSERT INTO track_artist (pid, name, name_order, sort_name, has_songs, has_non_compilation_tracks, album_count)
                         VALUES (?, ?, ?, ?, 1, 1, 1)",
                        params![pid, name, order, name],
                    )?;
                    Ok(())
                })?,
            };
            tx.execute(
                "UPDATE item SET artist = ?1, sort_artist = ?1, artist_order = ?2, track_artist_pid = ?3 WHERE pid = ?4",
                params![after.artist, order, ta, pid],
            )?;
            gone.track_artist = old.track_artist;
        }
        if let Some(r) = &aa {
            let album_pid = r.album.map(|a| a.1 as i64).unwrap_or(0);
            let artist_pid = r.artist.map(|a| a.1 as i64).unwrap_or(0);
            let (album_order, album_artist_order) = sql_album_artist(
                &tx,
                after.album.as_deref().unwrap_or(""),
                after.effective_album_artist(),
                album_pid,
                r.album_is_new,
                artist_pid,
                r.artist_is_new,
                pid,
            )?;
            let aa_name = Some(after.effective_album_artist()).filter(|s| !s.is_empty());
            tx.execute(
                "UPDATE item SET album = ?1, sort_album = ?1, album_artist = ?2, sort_album_artist = ?2, album_pid = ?3,
                    artist_pid = ?4, album_order = ?5, album_artist_order = ?6 WHERE pid = ?7",
                params![after.album, aa_name, album_pid, artist_pid, album_order, album_artist_order, pid],
            )?;
            if album_pid != old.album {
                gone.album = old.album;
            }
            if artist_pid != old.artist {
                gone.artist = old.artist;
            }
        }
        if after.composer != before.composer {
            let (cp, order) = match after.composer.as_deref() {
                None => (0, 0),
                Some(name) => entity(&tx, &ENT_COMPOSER, name, |tx, pid, order| {
                    tx.execute(
                        "INSERT INTO composer (pid, name, name_order, sort_name, has_music) VALUES (?, ?, ?, ?, 1)",
                        params![pid, name, order, name],
                    )?;
                    Ok(())
                })?,
            };
            tx.execute(
                "UPDATE item SET composer = ?1, sort_composer = ?1, composer_order = ?2, composer_pid = ?3 WHERE pid = ?4",
                params![after.composer, order, cp, pid],
            )?;
            gone.composer = old.composer;
        }
        if after.media_kind != before.media_kind {
            set_media_kind_sql(&tx, pid, after.media_kind)?;
        }
        if after.genre != before.genre {
            let (gid, gorder) = match after.genre.as_deref() {
                None => (0, 0),
                Some(g) => genre(&tx, g)?,
            };
            tx.execute("UPDATE item SET genre_id = ?, genre_order = ? WHERE pid = ?", params![gid, gorder * 100, pid])?;
            gone.genre = old.genre;
        }
        tx.execute(
            "UPDATE item SET comment = ?, year = ?, track_number = ?, track_count = ?, disc_number = ?, disc_count = ?,
                date_modified = ? WHERE pid = ?",
            params![
                after.comment,
                after.year,
                after.track_number,
                after.track_count,
                after.disc_number,
                after.disc_count,
                now - CF_EPOCH,
                pid
            ],
        )?;
        if edit.artwork.is_some() {
            tx.execute(
                "UPDATE item SET artwork_status = ?, artwork_cache_id = ? WHERE pid = ?",
                params![if new_art.is_some() { 1 } else { 2 }, new_art.map(|n| n.0).unwrap_or(0), pid],
            )?;
        }
        cleanup_entities(&tx, &gone, pid)?;
        tx.commit()?;
        drop(lib);

        // --- ArtworkDB e iTunesCDB (Locations.itdb no cambia: su .cbk sigue valiendo) ---
        if let Some(a) = &art {
            std::fs::write(&artdb_path, a.to_bytes())?;
        }
        std::fs::write(&db_path, db.to_file(Some(HashAbKey { uuid: &uuid, rnd }))?)?;
        Ok(out)
    }
}
