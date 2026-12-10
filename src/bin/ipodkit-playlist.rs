//! Gestiona las listas de reproducción de un iPod (o de una copia de su base de datos).
//!
//! Uso: ipodkit-playlist [--dispositivo] <raíz del iPod> <orden> [argumentos]
//!   listas                          muestra todas las listas
//!   ver <lista>                     muestra las canciones de una lista
//!   crear <nombre>                  crea una lista vacía
//!   renombrar <lista> <nombre>      cambia el nombre
//!   borrar <lista>                  borra la lista (no las canciones)
//!   añadir <lista> <canción>...     añade canciones al final
//!   quitar <lista> <canción>...     quita canciones de la lista (siguen en el iPod)
//!
//! <lista> es su nombre exacto o su id; <canción> es su id o parte del título
//! (si un título coincide con varias canciones no se hace nada y se listan).
//! Por seguridad, si la raíz es una unidad (p. ej. `F:\`) las órdenes que modifican
//! necesitan `--dispositivo`.

use ipodkit::{hashab, Ipod};
use std::path::Path;

const USO: &str = "uso: ipodkit-playlist [--dispositivo] <raíz del iPod> listas | ver <lista> | crear <nombre> | \
renombrar <lista> <nombre> | borrar <lista> | añadir <lista> <canción>... | quitar <lista> <canción>...";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let device = args.iter().any(|a| a == "--dispositivo");
    args.retain(|a| a != "--dispositivo");
    if args.len() < 2 {
        eprintln!("{USO}");
        std::process::exit(2);
    }
    let root = Path::new(&args[0]).to_path_buf();
    let cmd = args[1].to_lowercase();
    let rest = args[2..].to_vec();
    let writes = !matches!(cmd.as_str(), "listas" | "ver");
    if writes && root.parent().is_none() && !device {
        eprintln!("{} es la raíz de una unidad: añade --dispositivo si de verdad quieres modificar el iPod", root.display());
        std::process::exit(2);
    }
    match run(&root, &cmd, &rest) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

fn need(rest: &[String], n: usize) -> ipodkit::Result<()> {
    if rest.len() < n {
        return Err(ipodkit::Error::Format(USO.into()));
    }
    Ok(())
}

/// Resuelve cada canción (id o parte del título) a su dbid; error si alguna no existe o es ambigua.
fn tracks(ipod: &Ipod, queries: &[String]) -> ipodkit::Result<Vec<u64>> {
    let mut out = Vec::new();
    for q in queries {
        let found = ipod.find_tracks(q)?;
        match found.len() {
            0 => return Err(ipodkit::Error::NotFound(format!("canción '{q}'"))),
            1 => out.push(found[0].dbid),
            n => {
                let mut msg = format!("'{q}' coincide con {n} canciones; no se hace nada. Indica el id:");
                for t in &found {
                    msg += &format!("\n  [{}] {} — {} ({})", t.id, t.artist().unwrap_or("?"), t.title().unwrap_or("?"), t.album().unwrap_or("?"));
                }
                return Err(ipodkit::Error::Format(msg));
            }
        }
    }
    Ok(out)
}

fn run(root: &Path, cmd: &str, rest: &[String]) -> ipodkit::Result<()> {
    let ipod = Ipod::open(root)?;
    let rnd = &hashab::LIBGPOD_RND;
    match cmd {
        "listas" => {
            for p in ipod.playlists()? {
                let kind = if p.is_master {
                    " [principal]"
                } else if p.is_smart {
                    " [inteligente]"
                } else {
                    ""
                };
                println!("{:#018x}  {}{}: {} canciones", p.id, p.name, kind, p.tracks.len());
            }
            return Ok(());
        }
        "ver" => {
            need(rest, 1)?;
            let p = ipod.find_playlist(&rest[0])?;
            let db = ipod.database()?;
            println!("{} ({} canciones)", p.name, p.tracks.len());
            for (i, d) in p.tracks.iter().enumerate() {
                if let Some(t) = db.tracks.iter().find(|t| t.dbid == *d) {
                    println!("{:4}. [{}] {} — {}", i + 1, t.id, t.artist().unwrap_or("?"), t.title().unwrap_or("?"));
                }
            }
            return Ok(());
        }
        "crear" => {
            need(rest, 1)?;
            let id = ipod.create_playlist(&rest.join(" "), rnd)?;
            println!("Creada la lista '{}' ({id:#018x})", rest.join(" ").trim());
        }
        "renombrar" => {
            need(rest, 2)?;
            let p = ipod.find_playlist(&rest[0])?;
            ipod.rename_playlist(p.id, &rest[1..].join(" "), rnd)?;
            println!("'{}' ahora se llama '{}'", p.name, rest[1..].join(" ").trim());
        }
        "borrar" => {
            need(rest, 1)?;
            let p = ipod.find_playlist(&rest[0])?;
            ipod.delete_playlist(p.id, rnd)?;
            println!("Borrada la lista '{}' (sus {} canciones siguen en el iPod)", p.name, p.tracks.len());
        }
        "añadir" | "anadir" => {
            need(rest, 2)?;
            let p = ipod.find_playlist(&rest[0])?;
            let ids = tracks(&ipod, &rest[1..])?;
            let n = ipod.add_to_playlist(p.id, &ids, rnd)?;
            println!("Añadidas {n} canciones a '{}' ({} ya estaban)", p.name, ids.len() - n);
        }
        "quitar" => {
            need(rest, 2)?;
            let p = ipod.find_playlist(&rest[0])?;
            let ids = tracks(&ipod, &rest[1..])?;
            let n = ipod.remove_from_playlist(p.id, &ids, rnd)?;
            println!("Quitadas {n} canciones de '{}'", p.name);
        }
        _ => return Err(ipodkit::Error::Format(USO.into())),
    }
    let v = ipod.verify_hashab()?;
    println!("Firmas: .cbk {} / iTunesCDB {}", ok(v.cbk_ok), ok(v.itunesdb_ok));
    Ok(())
}

fn ok(b: bool) -> &'static str {
    if b {
        "válida"
    } else {
        "NO válida"
    }
}
