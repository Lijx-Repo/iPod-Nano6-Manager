//! Añade canciones MP3 o AAC (.m4a) a un iPod (o a una copia de su base de datos).
//! Uso: ipodkit-add [--dispositivo] [--titulo <texto>] [--portada <imagen>] <raíz del iPod> <archivo.mp3|.m4a>...
//!
//! Por seguridad, si la raíz es una unidad (p. ej. `F:\`) hay que indicar `--dispositivo`.

use ipodkit::audio::TrackInfo;
use ipodkit::{hashab, Ipod};
use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let device = args.iter().any(|a| a == "--dispositivo");
    args.retain(|a| a != "--dispositivo");
    // --titulo <texto>: sustituye el título de las etiquetas (útil para pruebas).
    let mut title = None;
    if let Some(i) = args.iter().position(|a| a == "--titulo") {
        if i + 1 >= args.len() {
            eprintln!("--titulo necesita un valor");
            std::process::exit(2);
        }
        title = Some(args.remove(i + 1));
        args.remove(i);
    }
    // --portada <imagen>: usa esta imagen (JPEG/PNG) en vez de la incrustada en el archivo.
    let mut cover = None;
    if let Some(i) = args.iter().position(|a| a == "--portada") {
        if i + 1 >= args.len() {
            eprintln!("--portada necesita una imagen");
            std::process::exit(2);
        }
        cover = Some(args.remove(i + 1));
        args.remove(i);
    }
    if args.len() < 2 {
        eprintln!("uso: ipodkit-add [--dispositivo] <raíz del iPod> <archivo.mp3|.m4a>...");
        std::process::exit(2);
    }
    let root = Path::new(&args[0]);
    if root.parent().is_none() && !device {
        eprintln!("{} es la raíz de una unidad: añade --dispositivo si de verdad quieres escribir en el iPod", root.display());
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<()> {
        let ipod = Ipod::open(root)?;
        // Un lote: la base se escribe una vez al final y, si algo falla, el iPod queda como estaba.
        let batch = ipod.batch()?;
        for f in &args[1..] {
            let mut info = TrackInfo::from_file(Path::new(f))?;
            if let Some(t) = &title {
                info.title = t.clone();
            }
            if let Some(c) = &cover {
                info.artwork = Some(std::fs::read(c)?);
            }
            if info.artwork.is_none() {
                println!("(sin portada: el archivo no lleva imagen incrustada)");
            }
            let added = batch.add_track(Path::new(f), &info, &hashab::LIBGPOD_RND)?;
            println!(
                "Añadida: {} — {} ({}) → {}",
                info.artist.as_deref().unwrap_or("?"),
                info.title,
                info.album.as_deref().unwrap_or("?"),
                added.location
            );
            match added.artwork {
                Some((id, true)) => println!("  portada: reutilizada la imagen {id}"),
                Some((id, false)) => println!("  portada: imagen nueva {id}"),
                None => {}
            }
        }
        batch.commit()?;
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
