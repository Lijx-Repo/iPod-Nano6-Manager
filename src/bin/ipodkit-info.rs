//! Shows what is on an iPod without changing anything.
//! Usage: ipodkit-info <iPod root>     (e.g. `ipodkit-info F:\`)

use ipodkit::itunesdb::mhod;
use ipodkit::Ipod;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: ipodkit-info <iPod root>");
        std::process::exit(2);
    });
    if let Err(e) = run(&root) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(root: &str) -> ipodkit::Result<()> {
    let ipod = Ipod::open(root)?;

    println!("== Device ==");
    match ipod.sysinfo() {
        Ok(si) => {
            println!("Model:              {}", si.model_name());
            println!("FamilyID:           {:?} / UpdaterFamilyID: {:?}", si.family_id, si.updater_family_id);
            println!("Serial number:      {}", si.serial_number.as_deref().unwrap_or("?"));
            println!("FireWireGUID:       {}", si.firewire_guid.as_deref().map(hex).unwrap_or_default());
            println!("Firmware:           {}", si.visible_build_id.as_deref().unwrap_or("?"));
            println!("Required signature: {:?}", si.checksum_kind());
        }
        Err(e) => println!("SysInfoExtended not available: {e}"),
    }

    println!("\n== {} ==", ipod.itunesdb_path()?.file_name().unwrap().to_string_lossy());
    let db = ipod.database()?;
    let h = &db.header;
    println!("Compressed:      {}", db.compressed);
    println!("Version:         {:#x}", h.version);
    println!("Language:        {}", h.language);
    println!("Database ID:     {:016x}", h.db_id);
    println!("hashAB:          {}", h.hash_ab.as_deref().map(|x| format!("{}…", hex(&x[..8]))).unwrap_or("-".into()));
    println!("mhsd datasets:   {:?}", db.datasets);
    println!("Tracks:          {}", db.tracks.len());
    println!("Playlists:       {}", db.playlists.len());
    println!("Podcast lists:   {}", db.podcast_playlists.len());
    println!("Smart playlists: {}", db.smart_playlists.len());
    println!("Albums:          {}", db.albums.len());
    println!("Artists:         {}", db.artists.len());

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
        println!("  … and {} more", db.tracks.len() - 20);
    }
    for pl in db.playlists.iter().chain(&db.podcast_playlists).chain(&db.smart_playlists) {
        println!(
            "  Playlist '{}'{}{}: {} tracks",
            pl.name.as_deref().unwrap_or("(unnamed)"),
            if pl.is_master { " [master]" } else { "" },
            if pl.is_smart { " [smart]" } else { "" },
            pl.track_ids.len()
        );
    }
    for a in db.albums.iter().take(10) {
        println!("  Album {}: {}", a.id, a.strings.get(&mhod::ALBUM_NAME).map(String::as_str).unwrap_or("?"));
    }

    println!("\n== SQLite databases (iTunes Library.itlp) ==");
    for s in ipod.sqlite_dbs()? {
        println!("{}", s.path.file_name().unwrap().to_string_lossy());
        for t in &s.tables {
            println!("  {:<28} {:>6} rows  ({} columns)", t.name, t.rows, t.columns.len());
        }
    }

    println!("\n== Locations.itdb signature (.cbk) ==");
    match ipod.check_locations_cbk() {
        Ok((cbk, c)) => {
            println!("Blocks:          {} in the file, {} in the cbk", c.blocks_expected, c.blocks_in_cbk);
            println!("Block SHA1s:     {}", if c.mismatched_blocks.is_empty() { "correct".into() } else { format!("failing {:?}", c.mismatched_blocks) });
            println!("Final SHA1:      {}", if c.final_sha1_ok { "correct" } else { "does NOT match" });
            println!("hashAB:          {}…", hex(&cbk.signature[..8]));
        }
        Err(e) => println!("not available: {e}"),
    }

    println!("\n== hashAB verification ==");
    match ipod.verify_hashab() {
        Ok(v) => {
            let ok = |b: bool| if b { "VALID" } else { "NOT valid" };
            println!("Locations.itdb.cbk: {}", ok(v.cbk_ok));
            println!("iTunesCDB header:   {}", ok(v.itunesdb_ok));
        }
        Err(e) => println!("not available: {e}"),
    }
    Ok(())
}
