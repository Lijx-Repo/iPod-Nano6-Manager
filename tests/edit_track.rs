//! Edición de canciones sobre una copia de la base real (testdata/, no incluida en git).

use ipodkit::artwork::ArtworkDb;
use ipodkit::edit::TrackEdit;
use ipodkit::writer::DbFile;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const RND: &[u8; 23] = &hashab::LIBGPOD_RND;

struct Fixture {
    ipod: Ipod,
    dir: PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture(name: &str) -> Option<Fixture> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !src.join("iPod_Control/Artwork/ArtworkDB").exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-edit-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ipod = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    Some(Fixture { ipod, dir })
}

fn lib(ipod: &Ipod) -> Connection {
    Connection::open(ipod.itlp_dir().join("Library.itdb")).unwrap()
}

fn count(ipod: &Ipod, table: &str) -> i64 {
    lib(ipod).query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

fn counts(ipod: &Ipod) -> Vec<i64> {
    ["album", "artist", "genre_map", "composer", "track_artist", "item"].iter().map(|t| count(ipod, t)).collect()
}

/// mhit por dbid.
fn mhit(ipod: &Ipod, dbid: u64) -> ipodkit::tree::Chunk {
    let raw = DbFile::parse(&std::fs::read(ipod.itunesdb_path().unwrap()).unwrap()).unwrap();
    let ds = raw.datasets.iter().find(|d| d.header_u32(12) == Some(1)).unwrap();
    ds.children()[0]
        .children()
        .iter()
        .find(|t| u64::from_le_bytes(t.header[0x70..0x78].try_into().unwrap()) == dbid)
        .unwrap()
        .clone()
}

fn ids_in(raw: &DbFile, kind: u32) -> HashSet<u32> {
    raw.datasets
        .iter()
        .filter(|d| d.header_u32(12) == Some(kind))
        .flat_map(|d| d.children().iter().flat_map(|l| l.children()))
        .map(|c| c.header_u32(0x10).unwrap())
        .collect()
}

/// Integridad: iTunesCDB y SQLite coinciden, toda referencia apunta a algo que existe y las firmas valen.
fn check(ipod: &Ipod) {
    let db = ipod.database().unwrap();
    let raw = DbFile::parse(&std::fs::read(ipod.itunesdb_path().unwrap()).unwrap()).unwrap();
    let (albums, artists) = (ids_in(&raw, 4), ids_in(&raw, 8));
    let images: HashSet<u32> = ArtworkDb::parse(&std::fs::read(ipod.artwork_dir().join("ArtworkDB")).unwrap())
        .unwrap()
        .images()
        .iter()
        .map(|m| m.header_u32(0x10).unwrap())
        .collect();
    let ds = raw.datasets.iter().find(|d| d.header_u32(12) == Some(1)).unwrap();
    for t in ds.children()[0].children() {
        let (a, r, art) = (t.header_u32(0x120).unwrap(), t.header_u32(0x1E0).unwrap(), t.header_u32(0x160).unwrap());
        assert!(a == 0 || albums.contains(&a), "mhit apunta al álbum {a}, que no existe");
        assert!(r == 0 || artists.contains(&r), "mhit apunta al artista {r}, que no existe");
        assert!(art == 0 || images.contains(&art), "mhit apunta a la imagen {art}, que no existe");
    }
    let c = lib(ipod);
    assert_eq!(count(ipod, "item") as usize, db.tracks.len());
    for t in &db.tracks {
        let (title, album, artist): (String, Option<String>, Option<String>) = c
            .query_row("SELECT title, album, artist FROM item WHERE pid = ?", [t.dbid as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap();
        assert_eq!(Some(title.as_str()), t.title());
        assert_eq!(album.as_deref(), t.album());
        assert_eq!(artist.as_deref(), t.artist());
    }
    for (col, table, key) in [
        ("album_pid", "album", "pid"),
        ("artist_pid", "artist", "pid"),
        ("track_artist_pid", "track_artist", "pid"),
        ("composer_pid", "composer", "pid"),
        ("genre_id", "genre_map", "id"),
    ] {
        let bad: i64 = c
            .query_row(
                &format!("SELECT COUNT(*) FROM item WHERE COALESCE({col},0) != 0 AND {col} NOT IN (SELECT {key} FROM {table})"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad, 0, "item.{col} apunta a filas de {table} que no existen");
    }
    let wrong: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM album a WHERE item_count != (SELECT COUNT(*) FROM item i WHERE i.album_pid = a.pid)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(wrong, 0, "album.item_count no cuadra");
    let ok: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(ok, "ok");
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok, "{v:?}");
}

#[test]
fn la_base_original_cumple_las_comprobaciones() {
    let Some(f) = fixture("original") else { return };
    check(&f.ipod);
}

#[test]
fn cambia_textos_y_numeros_y_conserva_lo_demas() {
    let Some(f) = fixture("textos") else { return };
    let ipod = &f.ipod;
    let t = ipod.database().unwrap().tracks[10].clone();
    let before = mhit(ipod, t.dbid);
    let lists_before: Vec<Vec<u64>> = ipod.playlists().unwrap().into_iter().map(|p| p.tracks).collect();
    let n = counts(ipod);

    let e = TrackEdit {
        title: Some("  Título editado ".into()),
        comment: Some(Some("comentario de prueba".into())),
        year: Some(1999),
        track_number: Some(7),
        track_count: Some(12),
        disc_number: Some(1),
        disc_count: Some(2),
        ..Default::default()
    };
    let r = ipod.edit_track(t.dbid, &e, RND).unwrap();
    assert_eq!(r.after.title, "Título editado");
    let tags = ipod.track_tags(t.dbid).unwrap();
    assert_eq!(tags, r.after);
    assert_eq!((tags.year, tags.track_number, tags.track_count, tags.disc_number, tags.disc_count), (1999, 7, 12, 1, 2));
    assert_eq!(tags.comment.as_deref(), Some("comentario de prueba"));

    // Lo no editado sigue igual: id, archivo, reproducciones, álbum, artista, portada.
    let after = mhit(ipod, t.dbid);
    for off in [0x10usize, 0x18, 0x24, 0x28, 0x50, 0x54, 0x58, 0x68, 0x120, 0x160, 0x1E0] {
        assert_eq!(before.header_u32(off), after.header_u32(off), "mhit {off:#x}");
    }
    let t2 = ipod.database().unwrap().tracks.into_iter().find(|x| x.dbid == t.dbid).unwrap();
    assert_eq!(t2.ipod_path(), t.ipod_path());
    assert_eq!(t2.album(), t.album());
    let lists_after: Vec<Vec<u64>> = ipod.playlists().unwrap().into_iter().map(|p| p.tracks).collect();
    assert_eq!(lists_after, lists_before);
    assert_eq!(counts(ipod), n);
    let c = lib(ipod);
    let (y, tn, cm): (i64, i64, String) = c
        .query_row("SELECT year, track_number, comment FROM item WHERE pid = ?", [t.dbid as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    assert_eq!((y, tn, cm.as_str()), (1999, 7, "comentario de prueba"));
    check(ipod);

    // Borrar un campo con texto vacío y título vacío rechazado.
    ipod.edit_track(t.dbid, &TrackEdit { comment: Some(Some("".into())), ..Default::default() }, RND).unwrap();
    assert_eq!(ipod.track_tags(t.dbid).unwrap().comment, None);
    assert!(ipod.edit_track(t.dbid, &TrackEdit { title: Some("  ".into()), ..Default::default() }, RND).is_err());
    check(ipod);
}

#[test]
fn mover_a_album_nuevo_y_volver_deja_todo_igual() {
    let Some(f) = fixture("album") else { return };
    let ipod = &f.ipod;
    let db0 = ipod.database().unwrap();
    // Una canción de un álbum con varias canciones.
    let t = db0
        .tracks
        .iter()
        .find(|t| t.album().is_some() && db0.tracks.iter().filter(|o| o.album() == t.album()).count() > 2)
        .unwrap()
        .clone();
    let orig = ipod.track_tags(t.dbid).unwrap();
    let n0 = counts(ipod);
    let orders = |ipod: &Ipod| -> Vec<(i64, i64, i64, i64, i64)> {
        let c = lib(ipod);
        let mut s = c
            .prepare("SELECT pid, album_order, artist_order, genre_order, composer_order FROM item WHERE pid != ? ORDER BY pid")
            .unwrap();
        s.query_map([t.dbid as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let o0 = orders(ipod);

    let to_new = TrackEdit {
        artist: Some(Some("Aaa Artista Nuevo".into())),
        album: Some(Some("Aaa Álbum Nuevo".into())),
        album_artist: Some(Some("Aaa Artista Nuevo".into())),
        genre: Some(Some("Aaa Género Nuevo".into())),
        composer: Some(Some("Aaa Compositor Nuevo".into())),
        ..Default::default()
    };
    let r = ipod.edit_track(t.dbid, &to_new, RND).unwrap();
    assert!(!r.album_removed && !r.artist_removed);
    check(ipod);
    let n1 = counts(ipod);
    assert_eq!(n1, vec![n0[0] + 1, n0[1] + 1, n0[2] + 1, n0[3] + 1, n0[4] + 1, n0[5]]);
    let db1 = ipod.database().unwrap();
    assert_eq!((db1.albums.len(), db1.artists.len()), (db0.albums.len() + 1, db0.artists.len() + 1));
    let t1 = db1.tracks.iter().find(|x| x.dbid == t.dbid).unwrap();
    assert_eq!(t1.album(), Some("Aaa Álbum Nuevo"));

    // Volver a los datos originales: se reutilizan las entidades de antes y se quitan las nuevas.
    let back = TrackEdit {
        artist: Some(orig.artist.clone()),
        album: Some(orig.album.clone()),
        album_artist: Some(orig.album_artist.clone()),
        genre: Some(orig.genre.clone()),
        composer: Some(orig.composer.clone()),
        ..Default::default()
    };
    let r = ipod.edit_track(t.dbid, &back, RND).unwrap();
    assert!(r.album_removed && r.artist_removed);
    check(ipod);
    assert_eq!(counts(ipod), n0);
    let db2 = ipod.database().unwrap();
    assert_eq!((db2.albums.len(), db2.artists.len()), (db0.albums.len(), db0.artists.len()));
    assert_eq!(ipod.track_tags(t.dbid).unwrap(), orig);
    // El orden relativo del resto de canciones se conserva.
    let o2 = orders(ipod);
    for i in 1..o0.len() {
        for k in 0..4 {
            let get = |o: &(i64, i64, i64, i64, i64)| [o.1, o.2, o.3, o.4][k];
            assert_eq!(get(&o0[i - 1]).cmp(&get(&o0[i])), get(&o2[i - 1]).cmp(&get(&o2[i])), "orden {k} alterado");
        }
    }
}

#[test]
fn vaciar_un_album_lo_quita() {
    let Some(f) = fixture("vaciar") else { return };
    let ipod = &f.ipod;
    let db0 = ipod.database().unwrap();
    let Some(t) = db0
        .tracks
        .iter()
        .find(|t| t.album().is_some() && db0.tracks.iter().filter(|o| o.album() == t.album()).count() == 1)
        .cloned()
    else {
        return; // no hay álbumes de una sola canción
    };
    let n0 = counts(ipod);
    let other = db0.tracks.iter().find(|o| o.album().is_some() && o.album() != t.album()).unwrap();
    let other_tags = ipod.track_tags(other.dbid).unwrap();
    let r = ipod
        .edit_track(
            t.dbid,
            &TrackEdit {
                album: Some(other_tags.album.clone()),
                album_artist: Some(Some(other_tags.effective_album_artist().to_owned())),
                ..Default::default()
            },
            RND,
        )
        .unwrap();
    assert!(r.album_removed);
    assert_eq!(count(ipod, "album"), n0[0] - 1);
    check(ipod);
}

#[test]
fn cambiar_y_quitar_portada() {
    let Some(f) = fixture("portada") else { return };
    let ipod = &f.ipod;
    let art = |ipod: &Ipod| ArtworkDb::parse(&std::fs::read(ipod.artwork_dir().join("ArtworkDB")).unwrap()).unwrap();
    let n_images = art(ipod).images().len();
    let db = ipod.database().unwrap();
    // Canción con portada compartida.
    let all: Vec<(u64, u32)> = db.tracks.iter().map(|t| (t.dbid, mhit(ipod, t.dbid).header_u32(0x160).unwrap())).collect();
    let (dbid, old_img) = *all.iter().find(|(_, a)| *a != 0 && all.iter().filter(|x| x.1 == *a).count() > 1).unwrap();

    // Nueva portada: la imagen 240x240 de otra carátula, en PNG (no coincide con ninguna).
    let a = art(ipod);
    let other_img = a.images().iter().map(|m| m.header_u32(0x10).unwrap()).find(|i| *i != old_img).unwrap();
    let (w, h, px) = a.read_image(&ipod.artwork_dir(), other_img, 1073).unwrap();
    let mut png = Vec::new();
    ipodkit::artwork::rgb565_to_image(w, h, &px)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let r = ipod.edit_track(dbid, &TrackEdit { artwork: Some(Some(png)), ..Default::default() }, RND).unwrap();
    let (new_img, reused) = r.artwork.unwrap();
    assert!(!reused);
    assert_eq!(r.artwork_removed, None, "la antigua la siguen usando otras canciones");
    assert_eq!(art(ipod).images().len(), n_images + 1);
    assert_eq!(mhit(ipod, dbid).header_u32(0x160), Some(new_img));
    let (st, cache): (i64, i64) = lib(ipod)
        .query_row("SELECT artwork_status, artwork_cache_id FROM item WHERE pid = ?", [dbid as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert_eq!((st, cache), (1, new_img as i64));
    check(ipod);

    // Quitar la portada: la imagen nueva ya no la usa nadie y se borra.
    let r = ipod.edit_track(dbid, &TrackEdit { artwork: Some(None), ..Default::default() }, RND).unwrap();
    assert_eq!(r.artwork_removed, Some(new_img));
    assert_eq!(art(ipod).images().len(), n_images);
    let t = mhit(ipod, dbid);
    assert_eq!((t.header_u32(0x160), t.header[0xA4]), (Some(0), 2));
    let (st, cache): (i64, i64) = lib(ipod)
        .query_row("SELECT artwork_status, artwork_cache_id FROM item WHERE pid = ?", [dbid as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert_eq!((st, cache), (2, 0));
    check(ipod);
}
