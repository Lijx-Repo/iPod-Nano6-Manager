//! Borra canciones de un iPod (o de una copia de su base de datos).
//! Uso: ipodkit-remove [--dispositivo] <raíz del iPod> <id o título>...
//!
//! Un número se toma como id exacto; un texto busca en los títulos. Si un texto
//! coincide con varias canciones no se borra ninguna: se listan para elegir por id.
//! Por seguridad, si la raíz es una unidad (p. ej. `F:\`) hay que indicar `--dispositivo`.

use ipodkit::{hashab, Ipod};
use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let device = args.iter().any(|a| a == "--dispositivo");
    args.retain(|a| a != "--dispositivo");
    if args.len() < 2 {
        eprintln!("uso: ipodkit-remove [--dispositivo] <raíz del iPod> <id o título>...");
        std::process::exit(2);
    }
    let root = Path::new(&args[0]);
    if root.parent().is_none() && !device {
        eprintln!("{} es la raíz de una unidad: añade --dispositivo si de verdad quieres borrar del iPod", root.display());
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<bool> {
        let ipod = Ipod::open(root)?;
        // Un lote: la base se escribe una vez al final y, si algo falla, el iPod queda como estaba.
        let batch = ipod.batch()?;
        let mut all_ok = true;
        for q in &args[1..] {
            let found = batch.find_tracks(q)?;
            match found.len() {
                0 => {
                    eprintln!("'{q}': no hay ninguna canción");
                    all_ok = false;
                }
                1 => {
                    let r = batch.remove_track(found[0].dbid, &hashab::LIBGPOD_RND)?;
                    println!("Borrada [{}] {} ({})", r.id, r.title.as_deref().unwrap_or("?"), r.location.as_deref().unwrap_or("sin archivo"));
                    if r.album_removed {
                        println!("  también su álbum, que se ha quedado vacío");
                    }
                    if r.artist_removed {
                        println!("  también su artista de álbum, que se ha quedado sin canciones");
                    }
                    if let Some(a) = r.artwork_removed {
                        println!("  también su portada (imagen {a}), que ya no usaba ninguna otra canción");
                    }
                }
                n => {
                    eprintln!("'{q}' coincide con {n} canciones; no se borra ninguna. Indica el id:");
                    for t in &found {
                        eprintln!("  [{}] {} — {} ({})", t.id, t.artist().unwrap_or("?"), t.title().unwrap_or("?"), t.album().unwrap_or("?"));
                    }
                    all_ok = false;
                }
            }
        }
        batch.refresh_smart_playlists(&hashab::LIBGPOD_RND)?;
        batch.commit()?;
        let v = ipod.verify_hashab()?;
        println!("Canciones: {}", ipod.database()?.tracks.len());
        println!("Firmas: .cbk {} / iTunesCDB {}", ok(v.cbk_ok), ok(v.itunesdb_ok));
        Ok(all_ok)
    };
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

fn ok(b: bool) -> &'static str {
    if b {
        "válida"
    } else {
        "NO válida"
    }
}
