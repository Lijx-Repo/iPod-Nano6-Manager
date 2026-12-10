//! Expulsa o vuelve a montar un iPod sin desenchufarlo (Windows).
//! Uso: ipodkit-volume expulsar|montar <unidad>     (p. ej. `ipodkit-volume expulsar F:`)

use ipodkit::{volume, Ipod};
use std::path::Path;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("uso: ipodkit-volume expulsar|montar <unidad>");
        std::process::exit(2);
    }
    let root = Path::new(&args[1]);
    let run = || -> ipodkit::Result<()> {
        let letter = volume::drive_letter(root)?;
        let root = std::path::PathBuf::from(format!("{letter}:\\"));
        match args[0].as_str() {
            "expulsar" => {
                // Sólo se expulsa una unidad que sea un iPod.
                let ipod = Ipod::open(&root)?;
                let name = ipod.sysinfo().map(|s| s.model_name().to_owned()).unwrap_or_else(|_| "iPod".into());
                volume::eject(&root, Duration::from_secs(15))?;
                println!("{name} expulsado de {letter}: (ya se puede desconectar)");
            }
            "montar" => {
                volume::mount(&root, Duration::from_secs(20))?;
                let ipod = Ipod::open(&root)?;
                println!("iPod montado en {letter}: ({} canciones)", ipod.database()?.tracks.len());
            }
            other => return Err(ipodkit::Error::Format(format!("orden desconocida '{other}': usa expulsar o montar"))),
        }
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
