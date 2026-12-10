//! Listas de reproducción sobre una copia de la base real (testdata/, no incluida en git).

use ipodkit::writer::DbFile;
use ipodkit::{hashab, Ipod};
use rusqlite::Connection;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const RND: &[u8; 23] = &hashab::LIBGPOD_RND;

struct Fixture {
    copy: Ipod,
    dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn fixture(name: &str) -> Option<Fixture> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g");
    if !src.exists() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("ipodkit-pl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let copy = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    Some(Fixture { copy, dir })
}

fn lib(ipod: &Ipod) -> Connection {
    Connection::open(ipod.itlp_dir().join("Library.itdb")).unwrap()
}

/// Canciones de una lista en SQLite, por physical_order (que debe ser 0, 1, 2…).
fn sql_items(ipod: &Ipod, id: u64) -> Vec<u64> {
    let c = lib(ipod);
    let rows: Vec<(i64, i64)> = c
        .prepare("SELECT item_pid, physical_order FROM item_to_container WHERE container_pid = ? ORDER BY physical_order")
        .unwrap()
        .query_map([id as i64], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for (i, (_, o)) in rows.iter().enumerate() {
        assert_eq!(*o, i as i64, "physical_order no correlativo");
    }
    rows.into_iter().map(|r| r.0 as u64).collect()
}

fn name_orders(ipod: &Ipod) -> Vec<(String, i64)> {
    let c = lib(ipod);
    let mut s = c.prepare("SELECT name, name_order FROM container ORDER BY name_order").unwrap();
    s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

fn check(ipod: &Ipod) {
    let db = ipod.database().unwrap();
    assert_eq!(db.tracks.len(), 180, "las canciones no deben cambiar");
    // Ids de mhip únicos en toda la base (comparten contador con mhit/mhia/mhii).
    let raw = DbFile::parse(&std::fs::read(ipod.itunesdb_path().unwrap()).unwrap()).unwrap();
    let mut ids = HashSet::new();
    for sd in &raw.datasets {
        for l in sd.children() {
            for it in l.children() {
                if &it.tag == b"mhyp" {
                    for ip in it.children().iter().filter(|c| &c.tag == b"mhip") {
                        assert!(ids.insert(ip.header_u32(0x14).unwrap()), "id de mhip repetido");
                    }
                } else if matches!(&it.tag, b"mhit" | b"mhia" | b"mhii") {
                    assert!(ids.insert(it.header_u32(0x10).unwrap()), "id repetido");
                }
            }
        }
    }
    // Cada lista normal de iTunesCDB tiene su container con las mismas canciones.
    for p in ipod.playlists().unwrap().iter().filter(|p| !p.is_master && !p.is_smart) {
        let name: String = lib(ipod).query_row("SELECT name FROM container WHERE pid = ?", [p.id as i64], |r| r.get(0)).unwrap();
        assert_eq!(name, p.name);
        assert_eq!(sql_items(ipod, p.id), p.tracks, "lista '{}'", p.name);
    }
    // Cada container tiene su fila de container_ui en Dynamic.itdb (sin ella el iPod no muestra la lista).
    let pids = |c: &Connection, sql: &str| -> Vec<i64> {
        c.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    let dynamic = Connection::open(ipod.itlp_dir().join("Dynamic.itdb")).unwrap();
    assert_eq!(
        pids(&lib(ipod), "SELECT pid FROM container ORDER BY pid"),
        pids(&dynamic, "SELECT container_pid FROM container_ui ORDER BY container_pid"),
        "container y container_ui no coinciden"
    );
    let ok: String = lib(ipod).query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(ok, "ok");
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok, "{v:?}");
}

#[test]
fn crear_anadir_quitar_renombrar_y_borrar() {
    let Some(f) = fixture("ciclo") else { return };
    let ipod = &f.copy;
    let tracks: Vec<u64> = ipod.database().unwrap().tracks.iter().map(|t| t.dbid).collect();

    let id = ipod.create_playlist("  Mi lista  ", RND).unwrap();
    let p = ipod.find_playlist("mi LISTA").unwrap();
    assert_eq!((p.id, p.name.as_str(), p.tracks.len(), p.is_master, p.is_smart), (id, "Mi lista", 0, false, false));
    assert_eq!(ipod.find_playlist(&format!("{id:#x}")).unwrap().id, id);
    check(ipod);
    assert_eq!(
        name_orders(ipod).iter().map(|(n, o)| (n.as_str(), *o)).collect::<Vec<_>>(),
        vec![("iPod de Tinaut1986", 100), ("Audiolibros", 200), ("Mi lista", 300), ("Música", 400)]
    );

    // Añadir respeta el orden dado y salta repetidas.
    let pick = [tracks[50], tracks[3], tracks[120], tracks[3]];
    assert_eq!(ipod.add_to_playlist(id, &pick, RND).unwrap(), 3);
    assert_eq!(ipod.find_playlist("Mi lista").unwrap().tracks, vec![tracks[50], tracks[3], tracks[120]]);
    assert_eq!(ipod.add_to_playlist(id, &[tracks[3]], RND).unwrap(), 0);
    assert_eq!(ipod.add_to_playlist(id, &[tracks[7]], RND).unwrap(), 1);
    check(ipod);

    // Quitar una del medio: el resto conserva el orden.
    assert_eq!(ipod.remove_from_playlist(id, &[tracks[3]], RND).unwrap(), 1);
    assert_eq!(ipod.find_playlist("Mi lista").unwrap().tracks, vec![tracks[50], tracks[120], tracks[7]]);
    check(ipod);

    // Renombrar reordena name_order.
    ipod.rename_playlist(id, "Zzz final", RND).unwrap();
    assert!(ipod.find_playlist("Mi lista").is_err());
    assert_eq!(ipod.find_playlist("zzz final").unwrap().tracks.len(), 3);
    assert_eq!(name_orders(ipod).last().unwrap(), &("Zzz final".to_string(), 400));
    check(ipod);

    // Borrar: desaparece de los dos sitios y las canciones siguen.
    ipod.delete_playlist(id, RND).unwrap();
    assert!(ipod.find_playlist("Zzz final").is_err());
    let n: i64 = lib(ipod).query_row("SELECT COUNT(*) FROM item_to_container WHERE container_pid = ?", [id as i64], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
    check(ipod);
}

#[test]
fn crear_y_borrar_deja_la_base_igual() {
    let Some(f) = fixture("idavuelta") else { return };
    let ipod = &f.copy;
    let body = |i: &Ipod| DbFile::parse(&std::fs::read(i.itunesdb_path().unwrap()).unwrap()).unwrap().body_bytes();
    let before = body(ipod);
    let orders = name_orders(ipod);
    let id = ipod.create_playlist("Temporal", RND).unwrap();
    let t = ipod.database().unwrap().tracks[0].dbid;
    ipod.add_to_playlist(id, &[t], RND).unwrap();
    ipod.delete_playlist(id, RND).unwrap();
    assert!(body(ipod) == before, "iTunesCDB ha cambiado");
    assert_eq!(name_orders(ipod), orders);
    check(ipod);
}

#[test]
fn principal_e_inteligentes_no_se_tocan() {
    let Some(f) = fixture("protegidas") else { return };
    let ipod = &f.copy;
    let t = ipod.database().unwrap().tracks[0].dbid;
    for p in ipod.playlists().unwrap().iter().filter(|p| p.is_master || p.is_smart) {
        assert!(ipod.rename_playlist(p.id, "x", RND).is_err(), "{}", p.name);
        assert!(ipod.delete_playlist(p.id, RND).is_err(), "{}", p.name);
        assert!(ipod.add_to_playlist(p.id, &[t], RND).is_err(), "{}", p.name);
        assert!(ipod.remove_from_playlist(p.id, &[t], RND).is_err(), "{}", p.name);
    }
    assert!(ipod.create_playlist("   ", RND).is_err());
    check(ipod);
}

#[test]
fn borrar_cancion_la_quita_de_las_listas() {
    let Some(f) = fixture("borrar") else { return };
    let ipod = &f.copy;
    let tracks: Vec<u64> = ipod.database().unwrap().tracks.iter().map(|t| t.dbid).collect();
    let id = ipod.create_playlist("Con borrada", RND).unwrap();
    ipod.add_to_playlist(id, &[tracks[0], tracks[1], tracks[2]], RND).unwrap();
    ipod.remove_track(tracks[1], RND).unwrap();
    let p = ipod.find_playlist("Con borrada").unwrap();
    assert_eq!(p.tracks, vec![tracks[0], tracks[2]]);
    // physical_order puede quedar con hueco tras borrar la canción; las demás siguen en orden.
    let c = lib(ipod);
    let rows: Vec<i64> = c
        .prepare("SELECT item_pid FROM item_to_container WHERE container_pid = ? ORDER BY physical_order")
        .unwrap()
        .query_map([id as i64], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows, vec![tracks[0] as i64, tracks[2] as i64]);
}
