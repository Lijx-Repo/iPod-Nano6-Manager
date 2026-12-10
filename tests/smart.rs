//! Listas inteligentes sobre una copia de la base real (testdata/).

use ipodkit::smart::*;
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
    let dir = std::env::temp_dir().join(format!("ipodkit-smart-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ipod = Ipod::open(src).unwrap().rewrite_copy(&dir, RND).unwrap();
    Some(Fixture { ipod, dir })
}

fn library(ipod: &Ipod) -> Connection {
    Connection::open(ipod.itlp_dir().join("Library.itdb")).unwrap()
}

/// Canciones de la lista en Library.itdb, en orden.
fn sql_members(ipod: &Ipod, id: u64) -> Vec<u64> {
    library(ipod)
        .prepare("SELECT item_pid FROM item_to_container WHERE container_pid = ? ORDER BY physical_order")
        .unwrap()
        .query_map([id as i64], |r| r.get::<_, i64>(0))
        .unwrap()
        .map(|r| r.unwrap() as u64)
        .collect()
}

fn signed(ipod: &Ipod) {
    let v = ipod.verify_hashab().unwrap();
    assert!(v.cbk_ok && v.itunesdb_ok, "{v:?}");
}

#[test]
fn mismo_formato_que_itunes() {
    // "Música" del iPod: tipo de contenido & 0x1021b1 y no & 0x208004.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/nano6g/iPod_Control/iTunes/iTunes Library.itlp/Library.itdb");
    if !src.exists() {
        return;
    }
    let c = Connection::open_with_flags(&src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let blob: Vec<u8> = c.query_row("SELECT smart_criteria FROM container WHERE distinguished_kind = 4", [], |r| r.get(0)).unwrap();
    let rules = SmartRules {
        matching: Match::All,
        rules: vec![Rule::MediaKind { kinds: 0x1021b1, negate: false }, Rule::MediaKind { kinds: 0x208004, negate: true }],
        limit: None,
    };
    assert_eq!(rules.to_slst(), blob);
}

#[test]
fn crear_leer_y_evaluar() {
    let Some(f) = fixture("crear") else { return };
    let ipod = &f.ipod;
    let db = ipod.database().unwrap();
    let stats = ipod.stats().unwrap();

    // Todas las reglas posibles se leen tal como se escribieron.
    let all_kinds = SmartRules {
        matching: Match::Any,
        rules: vec![
            Rule::Text { field: TextField::Artist, op: TextOp::Contains, value: "Uematsu".into() },
            Rule::Text { field: TextField::Genre, op: TextOp::IsNot, value: "Pop".into() },
            Rule::Number { field: NumField::Year, op: NumOp::GreaterThan, value: 2000 },
            Rule::NumberRange { field: NumField::Rating, from: 60, to: 100, negate: false },
            Rule::Date { field: DateField::Added, op: NumOp::LessThan, value: 1_500_000_000 },
            Rule::DateRange { field: DateField::LastPlayed, from: 1_400_000_000, to: 1_500_000_000, negate: true },
            Rule::InTheLast { field: DateField::LastPlayed, amount: 3, unit: TimeUnit::Weeks, negate: false },
            Rule::Compilation(true),
            Rule::MediaKind { kinds: 8, negate: true },
        ],
        limit: Some(Limit { kind: LimitKind::Hours, value: 2, order: LimitOrder::LeastRecentlyAdded }),
    };
    let id = ipod.create_smart_playlist("Todo tipo de reglas", &all_kinds, RND).unwrap();
    assert_eq!(ipod.smart_rules(id).unwrap(), all_kinds);
    signed(ipod);

    // Artista contiene "a" y valoración ≥ 4 estrellas.
    let rules = SmartRules {
        matching: Match::All,
        rules: vec![
            Rule::Text { field: TextField::Artist, op: TextOp::Contains, value: "A".into() },
            Rule::Number { field: NumField::Rating, op: NumOp::NotLessThan, value: 80 },
        ],
        limit: None,
    };
    let expected: Vec<u64> = db
        .tracks
        .iter()
        .filter(|t| t.artist().is_some_and(|a| a.to_lowercase().contains('a')) && stats[&t.dbid].rating >= 80)
        .map(|t| t.dbid)
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(ipod.preview_smart(&rules).unwrap(), expected);
    let id = ipod.create_smart_playlist("Buenas con A", &rules, RND).unwrap();
    let p = ipod.find_playlist("Buenas con A").unwrap();
    assert!(p.is_smart && p.id == id);
    assert_eq!(p.tracks, expected);
    assert_eq!(sql_members(ipod, id), expected);
    let ui: i64 = Connection::open(ipod.itlp_dir().join("Dynamic.itdb"))
        .unwrap()
        .query_row("SELECT COUNT(*) FROM container_ui WHERE container_pid = ?", [id as i64], |r| r.get(0))
        .unwrap();
    assert_eq!(ui, 1);
    signed(ipod);

    // Sus canciones no se tocan a mano; sí se puede renombrar y borrar.
    assert!(ipod.add_to_playlist(id, &[db.tracks[0].dbid], RND).is_err());
    ipod.rename_playlist(id, "Favoritas con A", RND).unwrap();
    assert_eq!(ipod.find_playlist("Favoritas con A").unwrap().tracks, expected);
    ipod.delete_playlist(id, RND).unwrap();
    assert!(ipod.find_playlist("Favoritas con A").is_err());
    assert!(sql_members(ipod, id).is_empty());
    signed(ipod);
}

#[test]
fn limites_y_fechas() {
    let Some(f) = fixture("limites") else { return };
    let ipod = &f.ipod;
    let db = ipod.database().unwrap();
    let stats = ipod.stats().unwrap();

    // Las 5 más escuchadas.
    let top = SmartRules {
        limit: Some(Limit { kind: LimitKind::Songs, value: 5, order: LimitOrder::MostPlayed }),
        ..Default::default()
    };
    let got = ipod.preview_smart(&top).unwrap();
    assert_eq!(got.len(), 5);
    let mut plays: Vec<u32> = stats.values().map(|s| s.play_count).collect();
    plays.sort_unstable_by(|a, b| b.cmp(a));
    let mut got_plays: Vec<u32> = got.iter().map(|d| stats[d].play_count).collect();
    got_plays.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(got_plays, plays[..5]);

    // 30 minutos al azar: no se pasa y no sobra ninguna que quepa.
    let half_hour = SmartRules {
        limit: Some(Limit { kind: LimitKind::Minutes, value: 30, order: LimitOrder::Random }),
        ..Default::default()
    };
    let got = ipod.preview_smart(&half_hour).unwrap();
    let len = |d: &u64| db.tracks.iter().find(|t| t.dbid == *d).unwrap().length_ms as u64;
    let total: u64 = got.iter().map(len).sum();
    assert!(total <= 30 * 60_000 && total > 20 * 60_000, "{total}");
    assert_eq!(got.iter().collect::<HashSet<_>>().len(), got.len());

    // Fechas: lo escuchado en el último mes y lo no escuchado nunca.
    let recent = SmartRules {
        rules: vec![Rule::InTheLast { field: DateField::LastPlayed, amount: 1, unit: TimeUnit::Months, negate: false }],
        ..Default::default()
    };
    let never = SmartRules { rules: vec![Rule::Number { field: NumField::PlayCount, op: NumOp::Is, value: 0 }], ..Default::default() };
    let month_ago = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 - 2_628_000;
    let n_recent = stats.values().filter(|s| s.last_played.is_some_and(|d| d > month_ago)).count();
    assert_eq!(ipod.preview_smart(&recent).unwrap().len(), n_recent);
    let n_never = stats.values().filter(|s| s.play_count == 0).count();
    assert_eq!(ipod.preview_smart(&never).unwrap().len(), n_never);
    let not_recent = SmartRules {
        rules: vec![Rule::InTheLast { field: DateField::LastPlayed, amount: 1, unit: TimeUnit::Months, negate: true }],
        ..Default::default()
    };
    assert_eq!(ipod.preview_smart(&not_recent).unwrap().len(), db.tracks.len() - n_recent);

    // Reglas no válidas.
    let bad = SmartRules { rules: vec![Rule::Text { field: TextField::Title, op: TextOp::Is, value: String::new() }], ..Default::default() };
    assert!(ipod.preview_smart(&bad).is_err());
}

#[test]
fn se_actualiza_al_refrescar() {
    let Some(f) = fixture("refrescar") else { return };
    let ipod = &f.ipod;
    let five = SmartRules { rules: vec![Rule::Number { field: NumField::Rating, op: NumOp::Is, value: 100 }], ..Default::default() };
    let id = ipod.create_smart_playlist("Cinco estrellas", &five, RND).unwrap();
    let before = ipod.find_playlist("Cinco estrellas").unwrap().tracks;
    // En otra lista inteligente: "está en Cinco estrellas".
    let nested = SmartRules { rules: vec![Rule::Playlist { id, negate: false }], ..Default::default() };
    let nested_id = ipod.create_smart_playlist("Copia", &nested, RND).unwrap();
    assert_eq!(ipod.find_playlist("Copia").unwrap().tracks, before);

    let t = ipod.database().unwrap().tracks.into_iter().find(|t| !before.contains(&t.dbid)).unwrap();
    ipod.set_rating(t.dbid, 100, RND).unwrap();
    assert_eq!(ipod.find_playlist("Cinco estrellas").unwrap().tracks, before, "no cambia sola");
    let r = ipod.refresh_smart_playlists(RND).unwrap();
    assert_eq!(r, vec![(id, before.len() + 1), (nested_id, before.len() + 1)]);
    let after = ipod.find_playlist("Cinco estrellas").unwrap().tracks;
    assert!(after.contains(&t.dbid));
    assert_eq!(sql_members(ipod, id), after);
    assert_eq!(ipod.find_playlist("Copia").unwrap().tracks, after);

    // Cambiar las reglas recalcula esa lista.
    let four = SmartRules { rules: vec![Rule::Number { field: NumField::Rating, op: NumOp::Is, value: 80 }], ..Default::default() };
    let n = ipod.set_smart_rules(id, &four, RND).unwrap();
    assert_eq!(ipod.smart_rules(id).unwrap(), four);
    assert_eq!(ipod.find_playlist("Cinco estrellas").unwrap().tracks.len(), n);
    assert!(ipod.set_smart_rules(ipod.create_playlist("Normal", RND).unwrap(), &four, RND).is_err());
    signed(ipod);
}

#[test]
fn reglas_como_texto() {
    let lists = |q: &str| -> ipodkit::Result<u64> {
        match q {
            "Favoritas" => Ok(42),
            _ => Err(ipodkit::Error::NotFound(q.into())),
        }
    };
    let names = |id: u64| if id == 42 { "Favoritas".to_string() } else { id.to_string() };
    for (text, rule) in [
        ("artista contiene Nobuo Uematsu", Rule::Text { field: TextField::Artist, op: TextOp::Contains, value: "Nobuo Uematsu".into() }),
        ("Género NO-ES \"Pop\"", Rule::Text { field: TextField::Genre, op: TextOp::IsNot, value: "Pop".into() }),
        ("estrellas >= 4", Rule::Number { field: NumField::Rating, op: NumOp::NotLessThan, value: 80 }),
        ("valoracion = 50", Rule::Number { field: NumField::Rating, op: NumOp::Is, value: 50 }),
        ("año entre 1990 y 1999", Rule::NumberRange { field: NumField::Year, from: 1990, to: 1999, negate: false }),
        ("duracion > 300", Rule::Number { field: NumField::Duration, op: NumOp::GreaterThan, value: 300_000 }),
        ("tamano < 10", Rule::Number { field: NumField::Size, op: NumOp::LessThan, value: 10 << 20 }),
        ("añadida en-los-ultimos 30 dias", Rule::InTheLast { field: DateField::Added, amount: 30, unit: TimeUnit::Days, negate: false }),
        ("escuchada no-en-los-ultimos 2 meses", Rule::InTheLast { field: DateField::LastPlayed, amount: 2, unit: TimeUnit::Months, negate: true }),
        ("no-recopilatorio", Rule::Compilation(false)),
        ("tipo es audiolibro,podcast", Rule::MediaKind { kinds: 12, negate: false }),
        ("en-lista Favoritas", Rule::Playlist { id: 42, negate: false }),
    ] {
        let r = Rule::parse(text, &lists).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(r, rule, "{text}");
        // Lo que se muestra se vuelve a leer igual.
        let shown = r.describe(&names);
        assert_eq!(Rule::parse(&shown, &lists).unwrap(), rule, "{shown}");
    }
    // Fechas: se leen y se muestran en hora local.
    let r = Rule::parse("anadida antes 2015-07-30", &lists).unwrap();
    assert_eq!(r.describe(&names), "anadida antes 2015-07-30");
    let r = Rule::parse("escuchada entre 2015-01-01 y 2015-12-31", &lists).unwrap();
    assert_eq!(r.describe(&names), "escuchada entre 2015-01-01 y 2015-12-31");
    for wrong in ["", "artista", "artista parece X", "estrellas >= muchas", "anio entre 1990 1999", "color es rojo", "en-lista Otra", "anadida antes 2015-13-01"] {
        assert!(Rule::parse(wrong, &lists).is_err(), "{wrong}");
    }
    let l = Limit::parse("25 canciones más-escuchadas").unwrap();
    assert_eq!(l, Limit { kind: LimitKind::Songs, value: 25, order: LimitOrder::MostPlayed });
    assert_eq!(Limit::parse(&l.describe()).unwrap(), l);
    assert_eq!(Limit::parse("2 horas").unwrap().order, LimitOrder::Random);
    assert!(Limit::parse("2 litros").is_err());
}

#[test]
fn desde_c() {
    use ipodkit::ffi::*;
    use std::ffi::{CStr, CString};
    use std::ptr;
    let Some(f) = fixture("c") else { return };
    unsafe {
        let mut h = ptr::null_mut();
        let root = CString::new(f.dir.to_str().unwrap()).unwrap();
        assert_eq!(ipodkit_open(root.as_ptr(), &mut h), IPODKIT_OK);
        let texts = [CString::new("estrellas >= 4").unwrap(), CString::new("anio > 2000").unwrap()];
        let rules: Vec<*const std::ffi::c_char> = texts.iter().map(|c| c.as_ptr()).collect();
        let name = CString::new("Buenas y nuevas").unwrap();
        let limit = CString::new("10 canciones mejor-valoradas").unwrap();
        let mut id = 0u64;
        assert_eq!(ipodkit_smart_create(h, name.as_ptr(), rules.as_ptr(), 2, false, limit.as_ptr(), &mut id), IPODKIT_OK);
        let mut s = ptr::null_mut();
        assert_eq!(ipodkit_smart_describe(h, id, &mut s), IPODKIT_OK);
        let text = CStr::from_ptr(s).to_str().unwrap().to_owned();
        ipodkit_string_free(s);
        assert_eq!(text, "cumplen todas:\n  estrellas >= 4\n  anio > 2000\nlímite: 10 canciones mejor-valoradas\n");
        let bad = CString::new("estrellas parece 4").unwrap();
        let bad_rules = [bad.as_ptr()];
        let mut n = 0usize;
        assert_eq!(ipodkit_smart_set_rules(h, id, bad_rules.as_ptr(), 1, false, ptr::null(), &mut n), IPODKIT_ERR_FORMAT);
        assert_eq!(ipodkit_smart_set_rules(h, id, ptr::null(), 0, false, limit.as_ptr(), &mut n), IPODKIT_OK);
        assert_eq!(n, 10);
        let mut lists = 0usize;
        assert_eq!(ipodkit_smart_refresh(h, &mut lists), IPODKIT_OK);
        assert_eq!(lists, 1);
        ipodkit_close(h);
    }
    signed(&f.ipod);
}
