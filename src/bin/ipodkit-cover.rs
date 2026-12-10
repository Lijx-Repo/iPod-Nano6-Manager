//! Guarda en PNG la portada de una canción del iPod. Solo lee.
//!
//! Uso: ipodkit-cover [--tamano <píxeles>] <raíz del iPod> <canción> <salida.png>
//!   <canción>: su id o parte del título (si coincide con varias, se usa la primera con portada).
//!   --tamano: el menor tamaño guardado que mida al menos esto de ancho (por defecto, el mayor).

use ipodkit::Ipod;
use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut size = 0;
    if let Some(i) = args.iter().position(|a| a == "--tamano") {
        size = match args.get(i + 1).and_then(|v| v.parse().ok()) {
            Some(v) => v,
            None => {
                eprintln!("--tamano necesita un número");
                std::process::exit(2);
            }
        };
        args.drain(i..i + 2);
    }
    if args.len() != 3 {
        eprintln!("uso: ipodkit-cover [--tamano <píxeles>] <raíz del iPod> <canción> <salida.png>");
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<()> {
        let ipod = Ipod::open(Path::new(&args[0]))?;
        let found = ipod.find_tracks(&args[1])?;
        if found.is_empty() {
            return Err(ipodkit::Error::NotFound(format!("canción '{}'", args[1])));
        }
        let Some(t) = found.iter().find(|t| t.artwork_id != 0) else {
            println!("'{}' no tiene portada", found[0].title().unwrap_or("?"));
            return Ok(());
        };
        let c = ipod.track_artwork(t.dbid, size)?.expect("tiene portada");
        std::fs::write(&args[2], c.to_png()?)?;
        println!(
            "[{}] {} — imagen {} de {}x{} guardada en {}",
            t.id,
            t.title().unwrap_or("?"),
            c.image_id,
            c.width,
            c.height,
            args[2]
        );
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
