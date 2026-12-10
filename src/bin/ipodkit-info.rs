//! Muestra lo que hay en un iPod sin modificar nada.
//! Uso: ipodkit-info <raíz del iPod>     (p. ej. `ipodkit-info F:\`)

use ipodkit::itunesdb::mhod;
use ipodkit::Ipod;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("uso: ipodkit-info <raíz del iPod>");
        std::process::exit(2);
    });
    if let Err(e) = run(&root) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(root: &str) -> ipodkit::Result<()> {
    let ipod = Ipod::open(root)?;

    println!("== Dispositivo ==");
    match ipod.sysinfo() {
        Ok(si) => {
            println!("Modelo:          {}", si.model_name());
            println!("FamilyID:        {:?} / UpdaterFamilyID: {:?}", si.family_id, si.updater_family_id);
            println!("Nº de serie:     {}", si.serial_number.as_deref().unwrap_or("?"));
            println!("FireWireGUID:    {}", si.firewire_guid.as_deref().map(hex).unwrap_or_default());
            println!("Firmware:        {}", si.visible_build_id.as_deref().unwrap_or("?"));
            println!("Firma requerida: {:?}", si.checksum_kind());
        }
        Err(e) => println!("SysInfoExtended no disponible: {e}"),
    }

    println!("\n== {} ==", ipod.itunesdb_path()?.file_name().unwrap().to_string_lossy());
    let db = ipod.database()?;
    let h = &db.header;
    println!("Comprimida:      {}", db.compressed);
    println!("Versión:         {:#x}", h.version);
    println!("Idioma:          {}", h.language);
    println!("ID base:         {:016x}", h.db_id);
    println!("hashAB:          {}", h.hash_ab.as_deref().map(|x| format!("{}…", hex(&x[..8]))).unwrap_or("-".into()));
    println!("Conjuntos mhsd:  {:?}", db.datasets);
    println!("Canciones:       {}", db.tracks.len());
    println!("Listas:          {}", db.playlists.len());
    println!("Listas podcast:  {}", db.podcast_playlists.len());
    println!("Listas intelig.: {}", db.smart_playlists.len());
    println!("Álbumes:         {}", db.albums.len());
    println!("Artistas:        {}", db.artists.len());

    for t in db.tracks.iter().take(20) {
        println!(
            "  [{}] {} — {} ({}) {}s {}",
            t.id,
            t.artist().unwrap_or("?"),
            t.title().unwrap_or("?"),
            t.album().unwrap_or("?"),
            t.length_ms / 1000,
            t.ipod_path().unwrap_or("")
        );
    }
    if db.tracks.len() > 20 {
        println!("  … y {} más", db.tracks.len() - 20);
    }
    for pl in db.playlists.iter().chain(&db.podcast_playlists).chain(&db.smart_playlists) {
        println!(
            "  Lista '{}'{}{}: {} canciones",
            pl.name.as_deref().unwrap_or("(sin nombre)"),
            if pl.is_master { " [principal]" } else { "" },
            if pl.is_smart { " [inteligente]" } else { "" },
            pl.track_ids.len()
        );
    }
    for a in db.albums.iter().take(10) {
        println!("  Álbum {}: {}", a.id, a.strings.get(&mhod::ALBUM_NAME).map(String::as_str).unwrap_or("?"));
    }

    println!("\n== Bases SQLite (iTunes Library.itlp) ==");
    for s in ipod.sqlite_dbs()? {
        println!("{}", s.path.file_name().unwrap().to_string_lossy());
        for t in &s.tables {
            println!("  {:<28} {:>6} filas  ({} columnas)", t.name, t.rows, t.columns.len());
        }
    }

    println!("\n== Firma de Locations.itdb (.cbk) ==");
    match ipod.check_locations_cbk() {
        Ok((cbk, c)) => {
            println!("Bloques:         {} en el archivo, {} en el cbk", c.blocks_expected, c.blocks_in_cbk);
            println!("SHA1 de bloques: {}", if c.mismatched_blocks.is_empty() { "correctos".into() } else { format!("fallan {:?}", c.mismatched_blocks) });
            println!("SHA1 final:      {}", if c.final_sha1_ok { "correcto" } else { "NO coincide" });
            println!("hashAB:          {}…", hex(&cbk.signature[..8]));
        }
        Err(e) => println!("no disponible: {e}"),
    }

    println!("\n== Verificación hashAB ==");
    match ipod.verify_hashab() {
        Ok(v) => {
            let ok = |b: bool| if b { "VÁLIDA" } else { "NO válida" };
            println!("Locations.itdb.cbk: {}", ok(v.cbk_ok));
            println!("Cabecera iTunesCDB: {}", ok(v.itunesdb_ok));
        }
        Err(e) => println!("no disponible: {e}"),
    }
    Ok(())
}
