//! Check the iPod library and repair what can be repaired.
//!
//! `Ipod::check` only reads and returns the list of problems. `Ipod::repair` fixes those that
//! can be fixed safely inside a batch (if anything fails, the iPod is left as it was) and
//! checks again.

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

/// A problem found.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Problem {
    /// The signatures are invalid: the iPod may not recognise the library.
    BadSignature { cbk_ok: bool, itunesdb_ok: bool },
    /// Audio file in `iPod_Control/Music` that belongs to no track (takes up space).
    OrphanAudio { path: PathBuf, size: u64 },
    /// Track whose audio file is missing.
    MissingAudio { dbid: u64, title: String, path: PathBuf },
    /// Stored cover that no track uses.
    UnusedArtwork { image_id: u32 },
    /// Track pointing to a cover that does not exist.
    BrokenArtwork { dbid: u64, title: String, image_id: u32 },
    /// Playlist with entries for tracks that no longer exist.
    PlaylistDanglingTracks { playlist: String, count: usize },
    /// Playlist without a row in `container_ui`: the iPod does not show it.
    PlaylistHidden { playlist: String, pid: i64 },
    /// Album with a wrong stored track count.
    AlbumCountWrong { album: String, pid: i64, stored: i64, real: i64 },
    /// Track that is in iTunesCDB but not in Library.itdb, or the other way round.
    TrackMismatch { dbid: u64, title: String, only_in: &'static str },
    /// Broken references inside the database (e.g. tracks with an album that does not exist).
    BrokenReference { what: String, count: usize },
    /// `PRAGMA integrity_check` fails on an SQLite database.
    SqliteCorrupt { file: String, message: String },
}

impl Problem {
    /// Description for display.
    pub fn describe(&self) -> String {
        match self {
            Problem::BadSignature { cbk_ok, itunesdb_ok } => format!(
                "invalid signatures (Locations.itdb.cbk {}, iTunesCDB {})",
                if *cbk_ok { "ok" } else { "bad" },
                if *itunesdb_ok { "ok" } else { "bad" }
            ),
            Problem::OrphanAudio { path, size } => {
                format!("audio file without a track: {} ({:.1} MB)", path.display(), *size as f64 / 1e6)
            }
            Problem::MissingAudio { title, path, .. } => format!("'{title}': its file {} is missing", path.display()),
            Problem::UnusedArtwork { image_id } => format!("cover {image_id} is unused"),
            Problem::BrokenArtwork { title, image_id, .. } => format!("'{title}': its cover {image_id} does not exist"),
            Problem::PlaylistDanglingTracks { playlist, count } => {
                format!("playlist '{playlist}': {count} entries for tracks that no longer exist")
            }
            Problem::PlaylistHidden { playlist, .. } => format!("playlist '{playlist}': the iPod does not show it (container_ui missing)"),
            Problem::AlbumCountWrong { album, stored, real, .. } => {
                format!("album '{album}': claims {stored} tracks but has {real}")
            }
            Problem::TrackMismatch { title, only_in, .. } => format!("'{title}' is only in {only_in}"),
            Problem::BrokenReference { what, count } => format!("{count} broken references: {what}"),
            Problem::SqliteCorrupt { file, message } => format!("{file} is corrupt: {message}"),
        }
    }

    /// Does `repair` fix it with these options?
    pub fn fixable(&self, opts: &RepairOptions) -> bool {
        match self {
            Problem::OrphanAudio { .. } => opts.orphans != OrphanAction::Keep,
            Problem::MissingAudio { .. } => opts.remove_missing,
            Problem::TrackMismatch { .. } | Problem::BrokenReference { .. } | Problem::SqliteCorrupt { .. } => false,
            _ => true,
        }
    }
}

/// What to do with audio that belongs to no track.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OrphanAction {
    /// Leave it (only reported).
    #[default]
    Keep,
    /// Delete it.
    Delete,
    /// Add it to the library using its tags (if it is MP3 or AAC).
    Adopt,
}

/// What to fix besides what is always safe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RepairOptions {
    pub orphans: OrphanAction,
    /// Remove from the library the tracks whose file is missing.
    pub remove_missing: bool,
}

/// Result of `repair`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepairReport {
    /// Problems that were there and are gone now.
    pub fixed: Vec<Problem>,
    /// Problems left after repairing.
    pub remaining: Vec<Problem>,
    /// Orphan files added to the library: (original file, track id).
    pub adopted: Vec<(PathBuf, u32)>,
}

const MUSIC_PREFIX: &str = ":iPod_Control:Music:";

/// Path relative to Music, lowercased and with `/` (for comparing).
fn music_key(rel: &str) -> String {
    rel.replace(['\\', ':'], "/").trim_start_matches('/').to_lowercase()
}

impl Ipod {
    /// Checks the library. Read-only.
    pub fn check(&self) -> Result<Vec<Problem>> {
        let mut out = Vec::new();

        // --- signatures ---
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
            out.push(Problem::BrokenReference { what: "iTunesCDB tracks with an album (mhia) that does not exist".into(), count: bad_album });
        }
        let bad_artist = tracks.iter().filter(|t| t.artist != 0 && !artists.contains(&t.artist)).count();
        if bad_artist > 0 {
            out.push(Problem::BrokenReference {
                what: "iTunesCDB tracks with an album artist (mhii) that does not exist".into(),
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

        // --- covers ---
        let artdb = self.artwork_dir().join("ArtworkDB");
        if artdb.exists() {
            let art = ArtworkDb::parse(&std::fs::read(&artdb)?)?;
            let images: Vec<u32> = art.images().iter().filter_map(|m| m.header_u32(0x10)).collect();
            // Used: those in iTunesCDB and, just in case, those named by Library.itdb.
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
            ("album_pid", "album", "pid", "tracks with an album that does not exist"),
            ("artist_pid", "artist", "pid", "tracks with an album artist that does not exist"),
            ("track_artist_pid", "track_artist", "pid", "tracks with an artist that does not exist"),
            ("composer_pid", "composer", "pid", "tracks with a composer that does not exist"),
            ("genre_id", "genre_map", "id", "tracks with a genre that does not exist"),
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

        // --- playlists ---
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

    /// Repairs what can be fixed with these options (in a batch: if anything fails, the iPod
    /// is left as it was) and checks again.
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

        // 1. Tracks without audio and broken covers.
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
        // 2. Orphan audio.
        for p in &todo {
            if let Problem::OrphanAudio { path, .. } = p {
                match opts.orphans {
                    OrphanAction::Keep => {}
                    OrphanAction::Delete => delete_after.push(path.clone()),
                    OrphanAction::Adopt => {
                        // Only what can be read as MP3 or AAC; the rest stays.
                        if let Ok(info) = TrackInfo::from_file(path) {
                            let a = b.add_track(path, &info, rnd)?;
                            report.adopted.push((path.clone(), a.id));
                            delete_after.push(path.clone());
                        }
                    }
                }
            }
        }
        // 3. Unused covers (recomputed after the previous steps).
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
        // 4. Playlists and albums.
        b.fix_playlists_and_albums()?;
        // 5. Signatures (always last: the previous steps change the database).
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

    /// Playlist entries without a track, playlists without `container_ui`, and album counts.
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
                    // (the writer recomputes the header's mhip count)
                    changed |= ch.len() != n;
                }
            }
        }
        if changed {
            // Signed in `resign`.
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

    /// Re-signs iTunesCDB and `Locations.itdb.cbk` for the current state of the database.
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

