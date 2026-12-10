//! Revisar la biblioteca del iPod y reparar lo que se pueda.
//!
//! `Ipod::check` solo lee y devuelve la lista de problemas. `Ipod::repair` arregla los que
//! tienen arreglo seguro dentro de un lote (si algo falla, el iPod queda como estaba) y
//! vuelve a revisar.

use crate::add::{child_text, dataset_list, hu32, hu64};
use crate::artwork::ArtworkDb;
use crate::audio::TrackInfo;
use crate::edit::TrackEdit;
use crate::playlist::{renumber_items, PLAYLIST_SETS, SORT_MANUAL};
use crate::writer::{DbFile, HashAbKey};
use crate::{Ipod, Result};
use rusqlite::{params, Connection};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

/// Un problema encontrado.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Problem {
    /// Las firmas no son válidas: el iPod puede no reconocer la biblioteca.
    BadSignature { cbk_ok: bool, itunesdb_ok: bool },
    /// Archivo de audio en `iPod_Control/Music` que no es de ninguna canción (ocupa espacio).
    OrphanAudio { path: PathBuf, size: u64 },
    /// Canción cuyo archivo de audio no está.
    MissingAudio { dbid: u64, title: String, path: PathBuf },
    /// Portada guardada que no usa ninguna canción.
    UnusedArtwork { image_id: u32 },
    /// Canción que apunta a una portada que no existe.
    BrokenArtwork { dbid: u64, title: String, image_id: u32 },
    /// Lista con entradas de canciones que ya no existen.
    PlaylistDanglingTracks { playlist: String, count: usize },
    /// Lista sin fila en `container_ui`: el iPod no la muestra.
    PlaylistHidden { playlist: String, pid: i64 },
    /// Recuento de canciones de un álbum mal guardado.
    AlbumCountWrong { album: String, pid: i64, stored: i64, real: i64 },
    /// Canción que está en iTunesCDB pero no en Library.itdb, o al revés.
    TrackMismatch { dbid: u64, title: String, only_in: &'static str },
    /// Referencias rotas dentro de la base (p. ej. canciones con un álbum que no existe).
    BrokenReference { what: String, count: usize },
    /// `PRAGMA integrity_check` falla en una base SQLite.
    SqliteCorrupt { file: String, message: String },
}

impl Problem {
    /// Descripción para mostrar.
    pub fn describe(&self) -> String {
        match self {
            Problem::BadSignature { cbk_ok, itunesdb_ok } => format!(
                "firmas no válidas (Locations.itdb.cbk {}, iTunesCDB {})",
                if *cbk_ok { "bien" } else { "mal" },
                if *itunesdb_ok { "bien" } else { "mal" }
            ),
            Problem::OrphanAudio { path, size } => {
                format!("archivo de audio sin canción: {} ({:.1} MB)", path.display(), *size as f64 / 1e6)
            }
            Problem::MissingAudio { title, path, .. } => format!("'{title}': falta su archivo {}", path.display()),
            Problem::UnusedArtwork { image_id } => format!("portada {image_id} sin usar"),
            Problem::BrokenArtwork { title, image_id, .. } => format!("'{title}': su portada {image_id} no existe"),
            Problem::PlaylistDanglingTracks { playlist, count } => {
                format!("lista '{playlist}': {count} entradas de canciones que ya no existen")
            }
            Problem::PlaylistHidden { playlist, .. } => format!("lista '{playlist}': el iPod no la muestra (falta container_ui)"),
            Problem::AlbumCountWrong { album, stored, real, .. } => {
                format!("álbum '{album}': dice tener {stored} canciones y tiene {real}")
            }
            Problem::TrackMismatch { title, only_in, .. } => format!("'{title}' solo está en {only_in}"),
            Problem::BrokenReference { what, count } => format!("{count} referencias rotas: {what}"),
            Problem::SqliteCorrupt { file, message } => format!("{file} dañada: {message}"),
        }
    }

    /// ¿Lo arregla `repair` con estas opciones?
    pub fn fixable(&self, opts: &RepairOptions) -> bool {
        match self {
            Problem::OrphanAudio { .. } => opts.orphans != OrphanAction::Keep,
            Problem::MissingAudio { .. } => opts.remove_missing,
            Problem::TrackMismatch { .. } | Problem::BrokenReference { .. } | Problem::SqliteCorrupt { .. } => false,
            _ => true,
        }
    }
}

/// Qué hacer con el audio que no es de ninguna canción.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OrphanAction {
    /// Dejarlo (solo se informa).
    #[default]
    Keep,
    /// Borrarlo.
    Delete,
    /// Añadirlo a la biblioteca con los datos de sus etiquetas (si es MP3 o AAC).
    Adopt,
}

/// Qué arreglar además de lo que siempre es seguro.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RepairOptions {
    pub orphans: OrphanAction,
    /// Quitar de la biblioteca las canciones cuyo archivo falta.
    pub remove_missing: bool,
}

/// Resultado de `repair`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepairReport {
    /// Problemas que había y ya no están.
    pub fixed: Vec<Problem>,
    /// Problemas que quedan tras reparar.
    pub remaining: Vec<Problem>,
    /// Archivos huérfanos añadidos a la biblioteca: (archivo original, id de la canción).
    pub adopted: Vec<(PathBuf, u32)>,
}

const MUSIC_PREFIX: &str = ":iPod_Control:Music:";

/// Ruta relativa a Music, en minúsculas y con `/` (para comparar).
fn music_key(rel: &str) -> String {
    rel.replace(['\\', ':'], "/").trim_start_matches('/').to_lowercase()
}

impl Ipod {
    /// Revisa la biblioteca. Solo lee.
    pub fn check(&self) -> Result<Vec<Problem>> {
        let mut out = Vec::new();

        // --- firmas ---
        let v = self.verify_hashab()?;
        if !v.cbk_ok || !v.itunesdb_ok {
            out.push(Problem::BadSignature { cbk_ok: v.cbk_ok, itunesdb_ok: v.itunesdb_ok });
        }

        // --- SQLite ---
        let itlp = self.itlp_dir();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&itlp)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "itdb"))
            .collect();
        files.sort();
        for f in &files {
            let c = Connection::open_with_flags(f, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let msgs: Vec<String> = c
                .prepare("PRAGMA integrity_check")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            if msgs != ["ok"] {
                out.push(Problem::SqliteCorrupt {
                    file: f.file_name().unwrap().to_string_lossy().into_owned(),
                    message: msgs.join("; "),
                });
            }
        }

        // --- iTunesCDB ---
        let mut db = DbFile::parse(&std::fs::read(self.itunesdb_path()?)?)?;
        struct T {
            dbid: u64,
            title: String,
            location: Option<String>,
            album: u32,
            artist: u32,
            art: u32,
        }
        let tracks: Vec<T> = dataset_list(&mut db, 1)
            .map(|l| {
                l.iter()
                    .map(|t| T {
                        dbid: hu64(t, 0x70),
                        title: child_text(t, 1).unwrap_or_default(),
                        location: child_text(t, 2),
                        album: hu32(t, 0x120),
                        artist: hu32(t, 0x1E0),
                        art: hu32(t, 0x160),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let dbids: HashSet<u64> = tracks.iter().map(|t| t.dbid).collect();
        let albums: HashSet<u32> = dataset_list(&mut db, 4).map(|l| l.iter().map(|a| hu32(a, 0x10)).collect()).unwrap_or_default();
        let artists: HashSet<u32> = dataset_list(&mut db, 8).map(|l| l.iter().map(|a| hu32(a, 0x10)).collect()).unwrap_or_default();
        let bad_album = tracks.iter().filter(|t| t.album != 0 && !albums.contains(&t.album)).count();
        if bad_album > 0 {
            out.push(Problem::BrokenReference { what: "canciones de iTunesCDB con un álbum (mhia) que no existe".into(), count: bad_album });
        }
        let bad_artist = tracks.iter().filter(|t| t.artist != 0 && !artists.contains(&t.artist)).count();
        if bad_artist > 0 {
            out.push(Problem::BrokenReference {
                what: "canciones de iTunesCDB con un artista de álbum (mhii) que no existe".into(),
                count: bad_artist,
            });
        }

        // --- audio ---
        let music = self.music_dir();
        let mut referenced: HashSet<String> = HashSet::new();
        for t in &tracks {
            let Some(loc) = &t.location else { continue };
            let rel = loc.strip_prefix(MUSIC_PREFIX).unwrap_or(loc.trim_start_matches(':'));
            referenced.insert(music_key(rel));
            let path: PathBuf = std::iter::once(music.clone()).chain(rel.split(':').filter(|c| !c.is_empty()).map(PathBuf::from)).collect();
            if !path.is_file() {
                out.push(Problem::MissingAudio { dbid: t.dbid, title: t.title.clone(), path });
            }
        }
        if music.is_dir() {
            let mut dirs: Vec<PathBuf> = std::fs::read_dir(&music)?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
            dirs.sort();
            for d in dirs {
                let mut fs: Vec<_> = std::fs::read_dir(&d)?.filter_map(|e| e.ok()).collect();
                fs.sort_by_key(|e| e.file_name());
                for e in fs {
                    let p = e.path();
                    if !p.is_file() {
                        continue;
                    }
                    let rel = format!("{}/{}", d.file_name().unwrap().to_string_lossy(), e.file_name().to_string_lossy());
                    if !referenced.contains(&music_key(&rel)) {
                        out.push(Problem::OrphanAudio { size: e.metadata().map(|m| m.len()).unwrap_or(0), path: p });
                    }
                }
            }
        }

        // --- portadas ---
        let artdb = self.artwork_dir().join("ArtworkDB");
        if artdb.exists() {
            let art = ArtworkDb::parse(&std::fs::read(&artdb)?)?;
            let images: Vec<u32> = art.images().iter().filter_map(|m| m.header_u32(0x10)).collect();
            // Usadas: las de iTunesCDB y, por si acaso, las que nombre Library.itdb.
            let mut used: HashSet<u32> = tracks.iter().map(|t| t.art).filter(|&a| a != 0).collect();
            let lib = Connection::open_with_flags(itlp.join("Library.itdb"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let cached: Vec<i64> = lib
                .prepare("SELECT DISTINCT artwork_cache_id FROM item WHERE COALESCE(artwork_cache_id, 0) != 0")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            used.extend(cached.into_iter().map(|v| v as u32));
            let have: HashSet<u32> = images.iter().copied().collect();
            for id in images.iter().filter(|i| !used.contains(i)) {
                out.push(Problem::UnusedArtwork { image_id: *id });
            }
            for t in tracks.iter().filter(|t| t.art != 0 && !have.contains(&t.art)) {
                out.push(Problem::BrokenArtwork { dbid: t.dbid, title: t.title.clone(), image_id: t.art });
            }
        }

        // --- Library.itdb ---
        let lib = Connection::open_with_flags(itlp.join("Library.itdb"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let items: HashMap<i64, String> = lib
            .prepare("SELECT pid, COALESCE(title, '') FROM item")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for t in tracks.iter().filter(|t| !items.contains_key(&(t.dbid as i64))) {
            out.push(Problem::TrackMismatch { dbid: t.dbid, title: t.title.clone(), only_in: "iTunesCDB" });
        }
        let mut only_lib: Vec<(&i64, &String)> = items.iter().filter(|(p, _)| !dbids.contains(&(**p as u64))).collect();
        only_lib.sort();
        for (p, title) in only_lib {
            out.push(Problem::TrackMismatch { dbid: *p as u64, title: title.clone(), only_in: "Library.itdb" });
        }
        for (col, table, key, what) in [
            ("album_pid", "album", "pid", "canciones con un álbum que no existe"),
            ("artist_pid", "artist", "pid", "canciones con un artista de álbum que no existe"),
            ("track_artist_pid", "track_artist", "pid", "canciones con un artista que no existe"),
            ("composer_pid", "composer", "pid", "canciones con un compositor que no existe"),
            ("genre_id", "genre_map", "id", "canciones con un género que no existe"),
        ] {
            let n: i64 = lib.query_row(
                &format!("SELECT COUNT(*) FROM item WHERE COALESCE({col},0) != 0 AND {col} NOT IN (SELECT {key} FROM {table})"),
                [],
                |r| r.get(0),
            )?;
            if n > 0 {
                out.push(Problem::BrokenReference { what: format!("{what} (Library.itdb)"), count: n as usize });
            }
        }
        let wrong: Vec<(i64, String, i64, i64)> = lib
            .prepare(
                "SELECT a.pid, COALESCE(a.name, ''), COALESCE(a.item_count, 0), (SELECT COUNT(*) FROM item i WHERE i.album_pid = a.pid) AS n
                 FROM album a WHERE COALESCE(a.item_count, 0) != n ORDER BY a.name",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (pid, album, stored, real) in wrong {
            out.push(Problem::AlbumCountWrong { album, pid, stored, real });
        }

        // --- listas ---
        let containers: Vec<(i64, String)> = lib
            .prepare("SELECT pid, COALESCE(name, '') FROM container ORDER BY name_order")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let names: HashMap<i64, String> = containers.iter().cloned().collect();
        let mut dangling: BTreeMap<String, usize> = BTreeMap::new();
        for sd in db.datasets.iter().filter(|d| PLAYLIST_SETS.contains(&d.header_u32(12).unwrap_or(0))) {
            for l in sd.children() {
                for p in l.children().iter().filter(|p| &p.tag == b"mhyp") {
                    let n = p.children().iter().filter(|c| &c.tag == b"mhip" && !dbids.contains(&hu64(c, 0x2C))).count();
                    if n > 0 {
                        let name = child_text(p, 1).unwrap_or_else(|| format!("{:#x}", hu64(p, 0x1C)));
                        let e = dangling.entry(name).or_default();
                        *e = (*e).max(n);
                    }
                }
            }
        }
        let sql_dangling: Vec<(i64, i64)> = lib
            .prepare("SELECT container_pid, COUNT(*) FROM item_to_container WHERE item_pid NOT IN (SELECT pid FROM item) GROUP BY container_pid")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (c, n) in sql_dangling {
            let name = names.get(&c).cloned().unwrap_or_else(|| format!("{c:#x}"));
            let e = dangling.entry(name).or_default();
            *e = (*e).max(n as usize);
        }
        for (playlist, count) in dangling {
            out.push(Problem::PlaylistDanglingTracks { playlist, count });
        }
        let dynamic = Connection::open_with_flags(itlp.join("Dynamic.itdb"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let with_ui: HashSet<i64> = dynamic
            .prepare("SELECT container_pid FROM container_ui")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for (pid, name) in &containers {
            if !with_ui.contains(pid) {
                out.push(Problem::PlaylistHidden { playlist: name.clone(), pid: *pid });
            }
        }

        out.sort();
        Ok(out)
    }

    /// Repara lo que tiene arreglo con estas opciones (en un lote: si algo falla, el iPod
    /// queda como estaba) y vuelve a revisar.
    pub fn repair(&self, opts: &RepairOptions, rnd: &[u8; 23]) -> Result<RepairReport> {
        let before = self.check()?;
        let todo: Vec<&Problem> = before.iter().filter(|p| p.fixable(opts)).collect();
        let mut report = RepairReport::default();
        if todo.is_empty() {
            report.remaining = before;
            return Ok(report);
        }
        let b = self.batch()?;
        let mut delete_after: Vec<PathBuf> = Vec::new();

        // 1. Canciones sin audio y portadas rotas.
        for p in &todo {
            match p {
                Problem::MissingAudio { dbid, .. } => {
                    b.remove_track(*dbid, rnd)?;
                }
                Problem::BrokenArtwork { dbid, .. } => {
                    b.edit_track(*dbid, &TrackEdit { artwork: Some(None), ..Default::default() }, rnd)?;
                }
                _ => {}
            }
        }
        // 2. Audio huérfano.
        for p in &todo {
            if let Problem::OrphanAudio { path, .. } = p {
                match opts.orphans {
                    OrphanAction::Keep => {}
                    OrphanAction::Delete => delete_after.push(path.clone()),
                    OrphanAction::Adopt => {
                        // Solo lo que se puede leer como MP3 o AAC; el resto se queda.
                        if let Ok(info) = TrackInfo::from_file(path) {
                            let a = b.add_track(path, &info, rnd)?;
                            report.adopted.push((path.clone(), a.id));
                            delete_after.push(path.clone());
                        }
                    }
                }
            }
        }
        // 3. Portadas sin usar (se recalculan tras los pasos anteriores).
        let unused: Vec<u32> = b
            .check()?
            .into_iter()
            .filter_map(|p| if let Problem::UnusedArtwork { image_id } = p { Some(image_id) } else { None })
            .collect();
        if !unused.is_empty() {
            let path = b.artwork_dir().join("ArtworkDB");
            let mut art = ArtworkDb::parse(&std::fs::read(&path)?)?;
            for id in unused {
                art.remove_image(&b.artwork_dir(), id)?;
            }
            std::fs::write(&path, art.to_bytes())?;
        }
        // 4. Listas y álbumes.
        b.fix_playlists_and_albums()?;
        // 5. Firmas (siempre al final: los pasos anteriores cambian la base).
        b.resign(rnd)?;
        b.commit()?;

        for p in delete_after {
            match std::fs::remove_file(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        let after = self.check()?;
        report.fixed = before.iter().filter(|p| !after.contains(p)).cloned().collect();
        report.remaining = after;
        Ok(report)
    }

    /// Entradas de listas sin canción, listas sin `container_ui` y recuentos de álbumes.
    fn fix_playlists_and_albums(&self) -> Result<()> {
        let path = self.itunesdb_path()?;
        let mut db = DbFile::parse(&std::fs::read(&path)?)?;
        let dbids: HashSet<u64> = dataset_list(&mut db, 1).map(|l| l.iter().map(|t| hu64(t, 0x70)).collect()).unwrap_or_default();
        let mut changed = false;
        for sd in db.datasets.iter_mut().filter(|d| PLAYLIST_SETS.contains(&d.header_u32(12).unwrap_or(0))) {
            for l in sd.children_mut().into_iter().flatten() {
                for p in l.children_mut().into_iter().flatten().filter(|p| &p.tag == b"mhyp") {
                    let ch = p.children_mut().unwrap();
                    let n = ch.len();
                    ch.retain(|c| !(&c.tag == b"mhip" && !dbids.contains(&hu64(c, 0x2C))));
                    // (el escritor recalcula el número de mhip de la cabecera)
                    changed |= ch.len() != n;
                }
            }
        }
        if changed {
            // Se firma en `resign`.
            std::fs::write(&path, db.to_file(None)?)?;
        }

        let mut lib = Connection::open(self.itlp_dir().join("Library.itdb"))?;
        let tx = lib.transaction()?;
        let affected: Vec<i64> = tx
            .prepare("SELECT DISTINCT container_pid FROM item_to_container WHERE item_pid NOT IN (SELECT pid FROM item)")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        tx.execute("DELETE FROM item_to_container WHERE item_pid NOT IN (SELECT pid FROM item)", [])?;
        for c in affected {
            renumber_items(&tx, c)?;
        }
        tx.execute(
            "UPDATE album SET item_count = (SELECT COUNT(*) FROM item i WHERE i.album_pid = album.pid)
             WHERE COALESCE(item_count, 0) != (SELECT COUNT(*) FROM item i WHERE i.album_pid = album.pid)",
            [],
        )?;
        let containers: Vec<i64> = tx.prepare("SELECT pid FROM container")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        tx.commit()?;

        let dynamic = Connection::open(self.itlp_dir().join("Dynamic.itdb"))?;
        for c in containers {
            dynamic.execute(
                "INSERT OR IGNORE INTO container_ui (container_pid, play_order, is_reversed, album_field_order, repeat_mode,
                    shuffle_items, has_been_shuffled)
                 VALUES (?, ?, 0, 1, 0, 0, 0)",
                params![c, SORT_MANUAL],
            )?;
        }
        Ok(())
    }

    /// Vuelve a firmar iTunesCDB y `Locations.itdb.cbk` con el estado actual de la base.
    pub fn resign(&self, rnd: &[u8; 23]) -> Result<()> {
        let uuid = self.hashab_uuid()?;
        let path = self.itunesdb_path()?;
        let db = DbFile::parse(&std::fs::read(&path)?)?;
        std::fs::write(&path, db.to_file(Some(HashAbKey { uuid: &uuid, rnd }))?)?;
        let itlp = self.itlp_dir();
        let loc = std::fs::read(itlp.join("Locations.itdb"))?;
        std::fs::write(itlp.join("Locations.itdb.cbk"), crate::cbk::build_hashab(&loc, &uuid, rnd))?;
        Ok(())
    }
}

