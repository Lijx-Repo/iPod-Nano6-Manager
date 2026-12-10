//! Añade canciones MP3 a un iPod (o a una copia de su base de datos).
//! Uso: ipodkit-add [--dispositivo] <raíz del iPod> <archivo.mp3>...
//!
//! Por seguridad, si la raíz es una unidad (p. ej. `F:\`) hay que indicar `--dispositivo`.

use ipodkit::audio::TrackInfo;
use ipodkit::{hashab, Ipod};
use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let device = args.iter().any(|a| a == "--dispositivo");
    args.retain(|a| a != "--dispositivo");
    if args.len() < 2 {
        eprintln!("uso: ipodkit-add [--dispositivo] <raíz del iPod> <archivo.mp3>...");
        std::process::exit(2);
    }
    let root = Path::new(&args[0]);
    if root.parent().is_none() && !device {
        eprintln!("{} es la raíz de una unidad: añade --dispositivo si de verdad quieres escribir en el iPod", root.display());
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<()> {
        let ipod = Ipod::open(root)?;
        for f in &args[1..] {
            let info = TrackInfo::from_file(Path::new(f))?;
            let added = ipod.add_track(Path::new(f), &info, &hashab::LIBGPOD_RND)?;
            println!(
                "Añadida: {} — {} ({}) → {}",
                info.artist.as_deref().unwrap_or("?"),
                info.title,
                info.album.as_deref().unwrap_or("?"),
                added.location
            );
        }
        let v = ipod.verify_hashab()?;
        println!("Canciones: {}", ipod.database()?.tracks.len());
        println!("Firmas: .cbk {} / iTunesCDB {}", ok(v.cbk_ok), ok(v.itunesdb_ok));
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn ok(b: bool) -> &'static str {
    if b {
        "válida"
    } else {
        "NO válida"
    }
}
