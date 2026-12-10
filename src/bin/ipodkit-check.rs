//! Revisa la biblioteca del iPod y, si se pide, repara lo que se pueda.
//!
//! Uso: ipodkit-check [--dispositivo] <raíz del iPod> [--reparar] [--huerfanos borrar|adoptar]
//!                    [--quitar-sin-audio]
//!   Sin --reparar solo lee y enumera los problemas.
//!   --reparar arregla lo seguro: firmas, portadas sin usar o rotas, listas con canciones que
//!     ya no existen o que el iPod no muestra, y recuentos de álbumes. Además:
//!   --huerfanos borrar   borra el audio que no es de ninguna canción
//!   --huerfanos adoptar  lo añade a la biblioteca con sus etiquetas (MP3/AAC)
//!   --quitar-sin-audio   quita de la biblioteca las canciones cuyo archivo falta
//! Por seguridad, si la raíz es una unidad (p. ej. `F:\`) y se repara, hay que indicar `--dispositivo`.

use ipodkit::check::{OrphanAction, RepairOptions};
use ipodkit::{hashab, Ipod};
use std::path::Path;

const USO: &str = "uso: ipodkit-check [--dispositivo] <raíz del iPod> [--reparar] [--huerfanos borrar|adoptar] [--quitar-sin-audio]";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut flag = |name: &str| match args.iter().position(|a| a == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    };
    let device = flag("--dispositivo");
    let repair = flag("--reparar");
    let remove_missing = flag("--quitar-sin-audio");
    let mut orphans = OrphanAction::Keep;
    if let Some(i) = args.iter().position(|a| a == "--huerfanos") {
        orphans = match args.get(i + 1).map(String::as_str) {
            Some("borrar") => OrphanAction::Delete,
            Some("adoptar") => OrphanAction::Adopt,
            _ => {
                eprintln!("--huerfanos necesita 'borrar' o 'adoptar'\n{USO}");
                std::process::exit(2);
            }
        };
        args.drain(i..i + 2);
    }
    if args.len() != 1 || args[0].starts_with("--") {
        eprintln!("{USO}");
        std::process::exit(2);
    }
    let root = Path::new(&args[0]);
    let opts = RepairOptions { orphans, remove_missing };
    if (repair || remove_missing || orphans != OrphanAction::Keep) && !repair {
        eprintln!("--huerfanos y --quitar-sin-audio solo tienen sentido con --reparar");
        std::process::exit(2);
    }
    if repair && root.parent().is_none() && !device {
        eprintln!("{} es la raíz de una unidad: añade --dispositivo si de verdad quieres reparar el iPod", root.display());
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<bool> {
        let ipod = Ipod::open(root)?;
        if !repair {
            let problems = ipod.check()?;
            if problems.is_empty() {
                println!("Sin problemas");
                return Ok(true);
            }
            println!("{} problemas:", problems.len());
            for p in &problems {
                let how = if p.fixable(&RepairOptions::default()) {
                    " [--reparar]"
                } else if p.fixable(&RepairOptions { orphans: OrphanAction::Delete, remove_missing: true }) {
                    " [--reparar con opción]"
                } else {
                    ""
                };
                println!("  - {}{how}", p.describe());
            }
            return Ok(false);
        }
        let r = ipod.repair(&opts, &hashab::LIBGPOD_RND)?;
        println!("Reparados: {}", r.fixed.len());
        for p in &r.fixed {
            println!("  + {}", p.describe());
        }
        for (path, id) in &r.adopted {
            println!("  + añadido a la biblioteca: {} → [{id}]", path.display());
        }
        if r.remaining.is_empty() {
            println!("Sin problemas pendientes");
        } else {
            println!("Quedan {}:", r.remaining.len());
            for p in &r.remaining {
                println!("  - {}", p.describe());
            }
        }
        let v = ipod.verify_hashab()?;
        println!(
            "Firmas: .cbk {} / iTunesCDB {}",
            if v.cbk_ok { "válida" } else { "NO válida" },
            if v.itunesdb_ok { "válida" } else { "NO válida" }
        );
        Ok(r.remaining.is_empty())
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
